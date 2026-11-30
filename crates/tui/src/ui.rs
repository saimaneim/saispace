//! Rendering. Only foreground colors from the ANSI base set and modifiers:
//! backgrounds stay `Color::Reset` so the user's terminal theme shows through.

use crate::app::{App, Detail, Mode, Notice, StatusInfo, View};
use chrono::Local;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{List, ListItem, ListState, Paragraph, Wrap};
use saispace_core::{LinkDirection, MemoryKind, short_id};

const ACCENT: Color = Color::Blue;

fn accent() -> Style {
    Style::new().fg(ACCENT).add_modifier(Modifier::BOLD)
}

fn dim() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}

fn heading(text: &str) -> Line<'static> {
    Line::styled(text.to_string(), accent())
}

#[must_use]
pub fn kind_label(kind: MemoryKind) -> &'static str {
    match kind {
        MemoryKind::Decision => "decisión",
        MemoryKind::Architecture => "arquitectura",
        MemoryKind::Bugfix => "arreglo",
        MemoryKind::Pattern => "patrón",
        MemoryKind::Config => "config",
        MemoryKind::Discovery => "hallazgo",
        MemoryKind::Preference => "preferencia",
        MemoryKind::SessionSummary => "sesión",
        MemoryKind::Note => "nota",
    }
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    draw_header(frame, header, app);
    match app.view {
        View::List => draw_list(frame, body, app),
        View::Detail => draw_detail(frame, body, app),
        View::Status => draw_status(frame, body, app.status.as_ref()),
    }
    draw_footer(frame, footer, app);
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let mut spans = Vec::new();
    for view in View::ALL {
        let style = if view == app.view {
            accent().add_modifier(Modifier::UNDERLINED)
        } else {
            dim()
        };
        spans.push(Span::styled(view.title(), style));
        spans.push(Span::raw("  "));
    }
    if let Some(project) = &app.project {
        spans.push(Span::styled(project.clone(), dim()));
    }
    frame.render_widget(Line::from(spans), area);
}

fn draw_list(frame: &mut Frame, area: Rect, app: &mut App) {
    let searching = app.mode == Mode::Search || !app.query.is_empty();
    let [search, rows] =
        Layout::vertical([Constraint::Length(u16::from(searching)), Constraint::Min(0)])
            .areas(area);
    if searching {
        let mut line = vec![Span::styled("/ ", accent()), Span::raw(app.query.clone())];
        if app.mode == Mode::Search {
            line.push(Span::styled("_", accent()));
        }
        frame.render_widget(Line::from(line), search);
    }
    if app.memories.is_empty() {
        let text = if app.query.is_empty() {
            "Sin memorias"
        } else {
            "Sin resultados"
        };
        frame.render_widget(Line::styled(text, dim()), rows);
        return;
    }
    let items: Vec<ListItem> = app
        .memories
        .iter()
        .map(|m| {
            let preview = m.content.lines().next().unwrap_or_default();
            ListItem::new(Line::from(vec![
                Span::styled(format!("{:<13}", kind_label(m.kind)), dim()),
                Span::raw(m.title.clone()),
                Span::styled(format!("  {preview}"), dim()),
            ]))
        })
        .collect();
    let list = List::new(items)
        .highlight_style(accent())
        .highlight_symbol("› ");
    let mut state = ListState::default()
        .with_offset(app.list_offset)
        .with_selected(Some(app.selected));
    frame.render_stateful_widget(list, rows, &mut state);
    app.list_offset = state.offset();
}

fn detail_text(detail: &Detail) -> Text<'static> {
    let m = &detail.memory;
    let mut lines = vec![heading(&m.title)];
    let mut meta = vec![
        kind_label(m.kind).to_string(),
        m.project_name
            .clone()
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| "global".to_string()),
        m.updated_at
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        short_id(m.id),
    ];
    if let Some(topic) = &m.topic_key {
        meta.push(topic.clone());
    }
    lines.push(Line::styled(meta.join(" · "), dim()));
    lines.push(Line::raw(""));
    lines.extend(m.content.lines().map(|l| Line::raw(l.to_string())));

    if !detail.links.is_empty() {
        lines.push(Line::raw(""));
        lines.push(heading("Enlaces"));
        for link in &detail.links {
            let arrow = match link.direction {
                LinkDirection::Out => "→",
                LinkDirection::In => "←",
            };
            let style = if link.archived { dim() } else { Style::new() };
            lines.push(Line::from(vec![
                Span::styled(format!("{arrow} {:<11}", link.relation.as_str()), dim()),
                Span::styled(link.title.clone(), style),
                Span::styled(format!("  {}", short_id(link.id)), dim()),
            ]));
        }
    }

    if !detail.timeline.is_empty() {
        lines.push(Line::raw(""));
        lines.push(heading("Historial"));
        for day in &detail.timeline {
            lines.push(Line::styled(
                day.date.format("%Y-%m-%d").to_string(),
                Style::new().add_modifier(Modifier::BOLD),
            ));
            for item in &day.items {
                let label = item.label.clone().unwrap_or_default();
                lines.push(Line::from(vec![
                    Span::styled(format!("  {label:<12}"), dim()),
                    Span::raw(item.title.clone()),
                ]));
            }
        }
    }
    Text::from(lines)
}

fn draw_detail(frame: &mut Frame, area: Rect, app: &mut App) {
    let Some(detail) = &app.detail else {
        frame.render_widget(Line::styled("Ninguna memoria abierta", dim()), area);
        return;
    };
    let paragraph = Paragraph::new(detail_text(detail)).wrap(Wrap { trim: false });
    let total = paragraph.line_count(area.width);
    let max_scroll =
        u16::try_from(total.saturating_sub(usize::from(area.height))).unwrap_or(u16::MAX);
    app.clamp_detail_scroll(max_scroll);
    frame.render_widget(paragraph.scroll((app.detail_scroll, 0)), area);
}

fn draw_status(frame: &mut Frame, area: Rect, status: Option<&StatusInfo>) {
    let Some(status) = status else {
        frame.render_widget(Line::styled("Cargando…", dim()), area);
        return;
    };
    let mut lines = Vec::new();
    if !status.checks.is_empty() {
        lines.push(heading("Comprobaciones"));
        for check in &status.checks {
            let (mark, color) = if check.ok {
                ("ok ", Color::Green)
            } else {
                ("MAL", Color::Red)
            };
            lines.push(Line::from(vec![
                Span::styled(mark, Style::new().fg(color).add_modifier(Modifier::BOLD)),
                Span::raw(format!(" {}: ", check.name)),
                Span::styled(check.detail.clone(), dim()),
            ]));
        }
        lines.push(Line::raw(""));
    }
    lines.push(heading("Memoria"));
    lines.push(Line::raw(format!(
        "{} memorias · {} sin usar",
        status.total_memories, status.never_used
    )));
    lines.push(Line::raw(""));
    lines.push(heading(&format!(
        "Conflictos pendientes: {}",
        status.conflicts.len()
    )));
    for conflict in &status.conflicts {
        lines.push(Line::raw(format!(
            "{}  ↔  {}",
            conflict.left, conflict.right
        )));
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let line = match &app.notice {
        Some(Notice::Info(text)) => Line::styled(text.clone(), Style::new().fg(ACCENT)),
        Some(Notice::Error(text)) => Line::styled(text.clone(), Style::new().fg(Color::Red)),
        None => Line::styled(hints(app), dim()),
    };
    frame.render_widget(line, area);
}

fn hints(app: &App) -> &'static str {
    match (app.mode, app.view) {
        (Mode::Search, _) => "Enter fijar · Esc borrar · ↑↓ mover",
        (Mode::Normal, View::List) => {
            "j/k mover · Enter abrir · / buscar · c copiar · Tab vista · q salir"
        }
        (Mode::Normal, View::Detail) => "j/k desplazar · c copiar · Esc volver · q salir",
        (Mode::Normal, View::Status) => "Tab vista · Esc volver · q salir",
    }
}
