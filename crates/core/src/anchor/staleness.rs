//! Pure staleness policy. No database, no filesystem and no clock.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnchorKind {
    Body,
    Signature,
    File,
}

impl AnchorKind {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "body" => Some(Self::Body),
            "signature" => Some(Self::Signature),
            "file" => Some(Self::File),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Body => "body",
            Self::Signature => "signature",
            Self::File => "file",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StaleReason {
    BodyChanged,
    SignatureChanged,
    FileChanged,
    SymbolRemoved,
    FileRemoved,
}

impl StaleReason {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BodyChanged => "body_changed",
            Self::SignatureChanged => "signature_changed",
            Self::FileChanged => "file_changed",
            Self::SymbolRemoved => "symbol_removed",
            Self::FileRemoved => "file_removed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StalenessVerdict {
    Fresh,
    Stale(StaleReason),
    Orphaned(StaleReason),
}

impl StalenessVerdict {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Stale(_) => "stale",
            Self::Orphaned(_) => "orphaned",
        }
    }

    #[must_use]
    pub fn reason(self) -> Option<StaleReason> {
        match self {
            Self::Fresh => None,
            Self::Stale(reason) | Self::Orphaned(reason) => Some(reason),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnchorSnapshot {
    pub kind: AnchorKind,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolSnapshot {
    pub body_hash: String,
    pub signature_hash: String,
    /// Hash of the whole file, used by the legacy `file` policy.
    pub content_hash: String,
    pub file_exists: bool,
    pub removed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub anchor_kind: AnchorKind,
}

/// `current` is `None` only when the caller knows the symbol is absent. A
/// deleted file must be passed as `Some` with `file_exists = false`, so a
/// `file` anchor reports `FileRemoved` rather than `SymbolRemoved`.
#[must_use]
pub fn evaluate_staleness(
    anchor: &AnchorSnapshot,
    current: Option<&SymbolSnapshot>,
    _policy: &Policy,
) -> StalenessVerdict {
    let Some(current) = current else {
        return StalenessVerdict::Orphaned(StaleReason::SymbolRemoved);
    };
    // A file anchor describes the file, not a symbol: a tombstoned symbol
    // says nothing about the file's content. The anchor's own kind decides,
    // whatever policy the caller attached to it.
    if anchor.kind == AnchorKind::File {
        return if !current.file_exists {
            StalenessVerdict::Orphaned(StaleReason::FileRemoved)
        } else if current.content_hash != anchor.hash {
            StalenessVerdict::Stale(StaleReason::FileChanged)
        } else {
            StalenessVerdict::Fresh
        };
    }
    if !current.file_exists {
        return StalenessVerdict::Orphaned(StaleReason::FileRemoved);
    }
    if current.removed {
        return StalenessVerdict::Orphaned(StaleReason::SymbolRemoved);
    }
    // The recorded hash belongs to the anchor's own kind, not the policy: a
    // body hash checked as a signature would always differ.
    match anchor.kind {
        AnchorKind::Body if current.body_hash != anchor.hash => {
            StalenessVerdict::Stale(StaleReason::BodyChanged)
        }
        AnchorKind::Signature if current.signature_hash != anchor.hash => {
            StalenessVerdict::Stale(StaleReason::SignatureChanged)
        }
        _ => StalenessVerdict::Fresh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(body: &str, signature: &str) -> SymbolSnapshot {
        SymbolSnapshot {
            body_hash: body.to_string(),
            signature_hash: signature.to_string(),
            content_hash: "file".to_string(),
            file_exists: true,
            removed: false,
        }
    }

    fn anchor(kind: AnchorKind, hash: &str) -> AnchorSnapshot {
        AnchorSnapshot {
            kind,
            hash: hash.to_string(),
        }
    }

    #[test]
    fn body_and_signature_are_independent() {
        let current = symbol("body2", "signature");
        assert_eq!(
            evaluate_staleness(
                &anchor(AnchorKind::Body, "body1"),
                Some(&current),
                &Policy {
                    anchor_kind: AnchorKind::Body
                }
            ),
            StalenessVerdict::Stale(StaleReason::BodyChanged)
        );
        assert_eq!(
            evaluate_staleness(
                &anchor(AnchorKind::Signature, "signature"),
                Some(&current),
                &Policy {
                    anchor_kind: AnchorKind::Signature
                }
            ),
            StalenessVerdict::Fresh
        );
    }

    #[test]
    fn removed_symbols_are_orphaned() {
        let mut current = symbol("b", "s");
        current.removed = true;
        assert_eq!(
            evaluate_staleness(
                &anchor(AnchorKind::Body, "b"),
                Some(&current),
                &Policy {
                    anchor_kind: AnchorKind::Body
                }
            ),
            StalenessVerdict::Orphaned(StaleReason::SymbolRemoved)
        );
    }

    #[test]
    fn a_file_anchor_is_stale_under_any_policy() {
        let current = symbol("b", "s");
        assert_eq!(
            evaluate_staleness(
                &anchor(AnchorKind::File, "old"),
                Some(&current),
                &Policy {
                    anchor_kind: AnchorKind::Body
                }
            ),
            StalenessVerdict::Stale(StaleReason::FileChanged)
        );
        assert_eq!(
            evaluate_staleness(
                &anchor(AnchorKind::File, "file"),
                Some(&current),
                &Policy {
                    anchor_kind: AnchorKind::Signature
                }
            ),
            StalenessVerdict::Fresh
        );
    }

    #[test]
    fn file_policy_keeps_old_behavior() {
        let current = symbol("b", "s");
        assert_eq!(
            evaluate_staleness(
                &anchor(AnchorKind::File, "old"),
                Some(&current),
                &Policy {
                    anchor_kind: AnchorKind::File
                }
            ),
            StalenessVerdict::Stale(StaleReason::FileChanged)
        );
    }
}
