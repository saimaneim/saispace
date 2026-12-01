use crate::db::Db;
use crate::error::{CoreError, CoreResult};
use crate::models::{AnchorState, MemoryScope, SearchHit, SearchKind};
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use uuid::Uuid;

const MAX_TERMS: usize = 16;
pub const DEFAULT_SEARCH_LIMIT: i64 = 20;
pub const MAX_SEARCH_LIMIT: i64 = 100;

/// Candidates fetched per requested hit, so recency and diversity can
/// re-order them without extra queries. Deterministic: no randomness.
const RERANK_FACTOR: i64 = 4;
const MAX_CANDIDATES: i64 = 400;
/// Relevance halves every 90 days without use, but never below the floor:
/// age may decide a tie, never bury a good memory on its own.
const DECAY_HALF_LIFE_DAYS: f64 = 90.0;
const DECAY_FLOOR: f64 = 0.75;
/// At most this many memories of one topic in the visible top-K.
const MAX_PER_TOPIC: usize = 2;
/// A memory whose files moved since it was written is demoted, not hidden:
/// the note may still be right, it just needs a look.
const STALE_PENALTY: f64 = 0.85;
/// One whose files are gone is demoted further.
const ORPHANED_PENALTY: f64 = 0.75;

/// Anything the ranking needs from `memories` besides the FTS row.
struct RankMeta {
    pinned: bool,
    protected: bool,
    topic: Option<String>,
    last_seen: DateTime<Utc>,
}

/// One row of [`Db::rank_meta`].
type RankRow = (
    Uuid,
    bool,
    String,
    String,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    bool,
);

/// SQLite's `bm25` is negative and better when smaller: flip it so bigger is
/// better, and keep odd positive values from dominating.
fn relevance(rank: f64) -> f64 {
    if rank < 0.0 {
        -rank
    } else {
        1.0 / (1.0 + rank)
    }
}

/// Soft recency factor in `[DECAY_FLOOR, 1]`.
fn decay(age_days: f64) -> f64 {
    let fresh = 0.5_f64.powf(age_days.max(0.0) / DECAY_HALF_LIFE_DAYS);
    DECAY_FLOOR + (1.0 - DECAY_FLOOR) * fresh
}

/// Re-ranks FTS hits: relevance times a soft recency factor for memories,
/// pinned memories and preferences untouched, and no topic may take more
/// than [`MAX_PER_TOPIC`] slots of the visible top-K. Ties keep id order, so
/// the output is stable for the same data and query.
fn rerank(
    hits: Vec<SearchHit>,
    meta: &HashMap<Uuid, RankMeta>,
    anchors: &HashMap<Uuid, AnchorState>,
    now: DateTime<Utc>,
    limit: usize,
) -> Vec<SearchHit> {
    let mut scored: Vec<(f64, SearchHit)> = hits
        .into_iter()
        .map(|hit| {
            let mut score = relevance(hit.rank);
            if hit.kind == SearchKind::Memory
                && let Some(m) = meta.get(&hit.id)
                && !m.pinned
                && !m.protected
            {
                #[allow(clippy::cast_precision_loss)] // days as a float is exact enough
                let age_days = (now - m.last_seen).num_seconds() as f64 / 86_400.0;
                score *= decay(age_days);
            }
            let mut hit = hit;
            if hit.kind == SearchKind::Memory
                && let Some(state) = anchors.get(&hit.id)
                && *state != AnchorState::Fresh
            {
                score *= if *state == AnchorState::Orphaned {
                    ORPHANED_PENALTY
                } else {
                    STALE_PENALTY
                };
                hit.anchor = Some(state.as_str().to_string());
            }
            (score, hit)
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.id.cmp(&b.1.id))
    });

    let mut visible: Vec<SearchHit> = Vec::with_capacity(limit);
    let mut deferred: Vec<SearchHit> = Vec::new();
    let mut per_topic: HashMap<String, usize> = HashMap::new();
    for (_, hit) in scored {
        let topic = (hit.kind == SearchKind::Memory)
            .then(|| meta.get(&hit.id).and_then(|m| m.topic.clone()))
            .flatten();
        if let Some(topic) = topic {
            let seen = per_topic.entry(topic).or_insert(0);
            if *seen >= MAX_PER_TOPIC && visible.len() < limit {
                deferred.push(hit);
                continue;
            }
            *seen += 1;
        }
        visible.push(hit);
        if visible.len() == limit {
            break;
        }
    }
    visible.extend(
        deferred
            .into_iter()
            .take(limit.saturating_sub(visible.len())),
    );
    visible
}

/// Words that carry no meaning on their own; dropped unless nothing else is left.
pub(crate) const STOPWORDS: &[&str] = &[
    "a", "al", "como", "con", "de", "del", "el", "en", "es", "la", "las", "lo", "los", "o", "para",
    "pero", "por", "que", "se", "sin", "su", "sus", "un", "una", "unos", "unas", "y", "and", "for",
    "in", "is", "of", "on", "or", "the", "to", "with",
];

fn build_match_query(query: &str, any: bool) -> CoreResult<String> {
    let terms: Vec<&str> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let meaningful: Vec<&str> = terms
        .iter()
        .copied()
        .filter(|t| !STOPWORDS.contains(&t.to_lowercase().as_str()))
        .collect();
    let terms = if meaningful.is_empty() {
        terms
    } else {
        meaningful
    };
    let terms = &terms[..terms.len().min(MAX_TERMS)];
    let Some((last, head)) = terms.split_last() else {
        return Err(CoreError::Validation(
            "search query must contain at least one letter or digit".to_string(),
        ));
    };
    let mut parts: Vec<String> = head.iter().map(|t| format!("\"{t}\"")).collect();
    parts.push(format!("\"{last}\"*"));
    Ok(parts.join(if any { " OR " } else { " " }))
}

impl Db {
    /// Searches everything (`None`) or one project plus global rows.
    ///
    /// # Errors
    ///
    /// Returns an error if the search query fails.
    pub async fn search(
        &self,
        query: &str,
        project_id: Option<Uuid>,
        limit: Option<i64>,
    ) -> CoreResult<Vec<SearchHit>> {
        let scope = project_id.map_or(MemoryScope::All, MemoryScope::Project);
        self.search_scoped(query, scope, limit).await
    }

    /// Matches every term first; when nothing matches, retries with any term
    /// ranked by relevance, so one missing word does not hide the answer.
    ///
    /// # Errors
    ///
    /// Returns an error if the search query fails.
    pub async fn search_scoped(
        &self,
        query: &str,
        scope: MemoryScope,
        limit: Option<i64>,
    ) -> CoreResult<Vec<SearchHit>> {
        self.search_scoped_with(query, scope, limit, false).await
    }

    /// Like [`Self::search_scoped`], optionally including memories that were
    /// superseded: they leave the visible results but stay searchable for audit.
    ///
    /// # Errors
    ///
    /// Returns an error if the search query fails.
    pub async fn search_scoped_with(
        &self,
        query: &str,
        scope: MemoryScope,
        limit: Option<i64>,
        include_superseded: bool,
    ) -> CoreResult<Vec<SearchHit>> {
        let limit = limit
            .unwrap_or(DEFAULT_SEARCH_LIMIT)
            .clamp(1, MAX_SEARCH_LIMIT);
        let hits = self
            .run_search(
                &build_match_query(query, false)?,
                scope,
                limit,
                include_superseded,
            )
            .await?;
        if !hits.is_empty() {
            return Ok(hits);
        }
        self.run_search(
            &build_match_query(query, true)?,
            scope,
            limit,
            include_superseded,
        )
        .await
    }

    /// Rows whose title shares any word with `title`.
    pub(crate) async fn search_titles(
        &self,
        title: &str,
        scope: MemoryScope,
        limit: i64,
    ) -> CoreResult<Vec<SearchHit>> {
        self.run_search(
            &format!("title : ({})", build_match_query(title, true)?),
            scope,
            limit.clamp(1, MAX_SEARCH_LIMIT),
            false,
        )
        .await
    }

    async fn run_search(
        &self,
        match_query: &str,
        scope: MemoryScope,
        limit: i64,
        include_superseded: bool,
    ) -> CoreResult<Vec<SearchHit>> {
        let (mode, project_id) = match scope {
            MemoryScope::All => (0, None),
            MemoryScope::GlobalOnly => (1, None),
            MemoryScope::Project(id) => (2, Some(id)),
        };
        // A memory without project_id but with a project_name belongs to a
        // project that is not registered yet: it is not global.
        let hits = sqlx::query_as::<_, SearchHit>(
            r"
            SELECT kind,
                   ref_id AS id,
                   project_id,
                   title,
                   snippet(search_index, -1, '[', ']', '…', 12) AS snippet,
                   bm25(search_index, 0.0, 0.0, 0.0, 4.0, 1.0) AS rank
            FROM search_index
            WHERE search_index MATCH ?1
              AND (
                ?2 = 0
                OR (?2 = 2 AND project_id = ?3)
                OR (project_id IS NULL AND NOT (kind = 'memory' AND EXISTS (
                      SELECT 1 FROM memories m
                      WHERE m.id = search_index.ref_id AND m.project_name <> '')))
              )
              -- Superseded memories live on in the memory that replaced them.
              AND (?5 = 1 OR NOT (kind = 'memory' AND EXISTS (
                    SELECT 1 FROM memories m
                    WHERE m.id = search_index.ref_id AND m.superseded_by IS NOT NULL)))
            ORDER BY rank
            LIMIT ?4
            ",
        )
        .bind(match_query)
        .bind(mode)
        .bind(project_id)
        .bind((limit * RERANK_FACTOR).min(MAX_CANDIDATES))
        .bind(include_superseded)
        .fetch_all(&self.pool)
        .await?;
        let meta = self.rank_meta(&hits).await?;
        let memory_ids: Vec<Uuid> = hits
            .iter()
            .filter(|h| h.kind == SearchKind::Memory)
            .map(|h| h.id)
            .collect();
        let anchors = self.anchor_states(&memory_ids).await?;
        let visible = usize::try_from(limit).unwrap_or(1);
        Ok(rerank(hits, &meta, &anchors, Utc::now(), visible))
    }

    /// Metadata of the memory hits, in one query, for [`rerank`].
    async fn rank_meta(&self, hits: &[SearchHit]) -> CoreResult<HashMap<Uuid, RankMeta>> {
        let ids: Vec<Uuid> = hits
            .iter()
            .filter(|h| h.kind == SearchKind::Memory)
            .map(|h| h.id)
            .collect();
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "SELECT m.id, m.pinned, m.kind, COALESCE(m.topic_key, ''), m.updated_at, \
                    m.last_used_at,
                    EXISTS(SELECT 1 FROM memory_triggers t
                           WHERE t.memory_id = m.id AND t.pattern LIKE 'env:%')
             FROM memories m WHERE m.id IN (",
        );
        let mut separated = query.separated(", ");
        for id in &ids {
            separated.push_bind(*id);
        }
        separated.push_unseparated(")");
        let rows: Vec<RankRow> = query.build_query_as().fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, pinned, kind, topic, updated_at, last_used_at, host)| {
                    (
                        id,
                        RankMeta {
                            pinned,
                            protected: kind == "preference" || host,
                            topic: (!topic.is_empty()).then_some(topic),
                            last_seen: last_used_at.unwrap_or(updated_at),
                        },
                    )
                },
            )
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{RankMeta, build_match_query, rerank};
    use crate::models::{SearchHit, SearchKind};
    use chrono::{Duration, Utc};
    use std::collections::HashMap;
    use uuid::Uuid;

    fn hit(kind: SearchKind, rank: f64) -> SearchHit {
        SearchHit {
            kind,
            id: Uuid::now_v7(),
            project_id: None,
            title: "Memory".to_string(),
            snippet: String::new(),
            rank,
            anchor: None,
        }
    }

    fn meta(
        pinned: bool,
        protected: bool,
        topic: Option<&str>,
        last_seen: chrono::DateTime<Utc>,
    ) -> RankMeta {
        RankMeta {
            pinned,
            protected,
            topic: topic.map(str::to_string),
            last_seen,
        }
    }

    #[test]
    fn a_fresh_memory_beats_an_old_one_with_the_same_relevance() {
        let now = Utc::now();
        let fresh = hit(SearchKind::Memory, -5.0);
        let old = hit(SearchKind::Memory, -5.0);
        let map = HashMap::from([
            (fresh.id, meta(false, false, None, now)),
            (old.id, meta(false, false, None, now - Duration::days(400))),
        ]);
        let ranked = rerank(
            vec![old.clone(), fresh.clone()],
            &map,
            &HashMap::new(),
            now,
            10,
        );
        assert_eq!(ranked[0].id, fresh.id, "recency decides the tie");
        assert_eq!(ranked[1].id, old.id);
    }

    #[test]
    fn pinned_and_preferences_ignore_decay() {
        let now = Utc::now();
        let old_at = now - Duration::days(900);
        let contender = hit(SearchKind::Memory, -5.0);
        let pinned = hit(SearchKind::Memory, -5.0);
        let preference = hit(SearchKind::Memory, -5.0);
        let stale = hit(SearchKind::Memory, -5.0);
        let stale_id = stale.id;
        let map = HashMap::from([
            (contender.id, meta(false, false, None, now)),
            (pinned.id, meta(true, false, None, old_at)),
            (preference.id, meta(false, true, None, old_at)),
            (stale.id, meta(false, false, None, old_at)),
        ]);
        let ranked = rerank(
            vec![stale, pinned, preference, contender],
            &map,
            &HashMap::new(),
            now,
            10,
        );
        let order: Vec<Uuid> = ranked.iter().map(|h| h.id).collect();
        assert_eq!(order.len(), 4);
        assert_eq!(order[3], stale_id, "only the plain old memory is decayed");
    }

    #[test]
    fn one_topic_cannot_take_the_whole_top_k() {
        let now = Utc::now();
        let first = hit(SearchKind::Memory, -9.0);
        let second = hit(SearchKind::Memory, -8.0);
        let third = hit(SearchKind::Memory, -7.0);
        let deferred_id = third.id;
        let other = hit(SearchKind::Memory, -1.0);
        let map = HashMap::from([
            (first.id, meta(false, false, Some("deploy"), now)),
            (second.id, meta(false, false, Some("deploy"), now)),
            (third.id, meta(false, false, Some("deploy"), now)),
            (other.id, meta(false, false, Some("storage"), now)),
        ]);
        let ranked = rerank(
            vec![first, second, third, other],
            &map,
            &HashMap::new(),
            now,
            10,
        );
        let ids: Vec<Uuid> = ranked.iter().map(|h| h.id).collect();
        assert_eq!(ids.len(), 4, "the deferred one still appears, later");
        assert!(
            !ids[..3].contains(&deferred_id),
            "a third memory of one topic does not take a top-3 slot: {ids:?}"
        );
        assert_eq!(ids[3], deferred_id);
    }

    #[test]
    fn quotes_terms_and_prefixes_the_last() {
        assert_eq!(
            build_match_query("tauri v2 perm", false).ok().as_deref(),
            Some("\"tauri\" \"v2\" \"perm\"*")
        );
        assert_eq!(
            build_match_query("x\" NEAR b*", false).ok().as_deref(),
            Some("\"x\" \"NEAR\" \"b\"*")
        );
        assert!(build_match_query("  -- \"\" ", false).is_err());
    }

    #[test]
    fn drops_stopwords_and_joins_with_or_when_asked() {
        assert_eq!(
            build_match_query("desplegar el CRM en la NAS", false)
                .ok()
                .as_deref(),
            Some("\"desplegar\" \"CRM\" \"NAS\"*")
        );
        assert_eq!(
            build_match_query("cifrado claves", true).ok().as_deref(),
            Some("\"cifrado\" OR \"claves\"*")
        );
        assert_eq!(
            build_match_query("de la", false).ok().as_deref(),
            Some("\"de\" \"la\"*")
        );
    }
}
