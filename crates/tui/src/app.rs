//! Pure state machine: keys in, state changes and [`Effect`]s out. No IO here,
//! so every interaction can be tested without a terminal or a database.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use saispace_core::doctor::Check;
use saispace_core::{Memory, MemoryLink, TimelineDay};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    List,
    Detail,
    Status,
}

impl View {
    pub const ALL: [Self; 3] = [Self::List, Self::Detail, Self::Status];

    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::List => "Memorias",
            Self::Detail => "Detalle",
            Self::Status => "Estado",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::List => Self::Detail,
            Self::Detail => Self::Status,
            Self::Status => Self::List,
        }
    }

    fn previous(self) -> Self {
        match self {
            Self::List => Self::Status,
            Self::Detail => Self::List,
            Self::Status => Self::Detail,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Search,
}

/// Work the IO layer must do after a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Quit,
    ShowRecent,
    Search(String),
    OpenDetail(Uuid),
    LoadStatus,
    Copy(String),
}

#[derive(Debug, Clone)]
pub struct Detail {
    pub memory: Memory,
    pub links: Vec<MemoryLink>,
    pub timeline: Vec<TimelineDay>,
}

/// Two memories that contradict each other and wait for a decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingConflict {
    pub left: String,
    pub right: String,
}

#[derive(Debug, Clone, Default)]
pub struct StatusInfo {
    pub checks: Vec<Check>,
    pub total_memories: i64,
    pub never_used: i64,
    pub conflicts: Vec<PendingConflict>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    Info(String),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct App {
    pub view: View,
    pub mode: Mode,
    pub query: String,
    pub memories: Vec<Memory>,
    pub selected: usize,
    /// First visible row of the list, kept between frames so it scrolls smoothly.
    pub list_offset: usize,
    pub detail: Option<Detail>,
    pub detail_scroll: u16,
    pub status: Option<StatusInfo>,
    pub notice: Option<Notice>,
    pub project: Option<String>,
    pub should_quit: bool,
}

impl App {
    #[must_use]
    pub fn new(project: Option<String>, memories: Vec<Memory>) -> Self {
        Self {
            view: View::List,
            mode: Mode::Normal,
            query: String::new(),
            memories,
            selected: 0,
            list_offset: 0,
            detail: None,
            detail_scroll: 0,
            status: None,
            notice: None,
            project,
            should_quit: false,
        }
    }

    #[must_use]
    pub fn selected_memory(&self) -> Option<&Memory> {
        self.memories.get(self.selected)
    }

    pub fn set_memories(&mut self, memories: Vec<Memory>) {
        self.memories = memories;
        self.selected = 0;
        self.list_offset = 0;
    }

    pub fn set_detail(&mut self, detail: Detail) {
        self.detail = Some(detail);
        self.detail_scroll = 0;
    }

    pub fn set_status(&mut self, status: StatusInfo) {
        self.status = Some(status);
    }

    pub fn notify(&mut self, notice: Notice) {
        self.notice = Some(notice);
    }

    /// Keeps the detail scroll inside the rendered text.
    pub fn clamp_detail_scroll(&mut self, max: u16) {
        self.detail_scroll = self.detail_scroll.min(max);
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        if key.kind == KeyEventKind::Release {
            return Vec::new();
        }
        self.notice = None;
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return self.quit();
        }
        match self.mode {
            Mode::Search => self.search_key(key),
            Mode::Normal => self.normal_key(key),
        }
    }

    fn quit(&mut self) -> Vec<Effect> {
        self.should_quit = true;
        vec![Effect::Quit]
    }

    fn search_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        match key.code {
            // Terminals send Esc+key as one Alt+key event when typed fast.
            KeyCode::Char(c) if key.modifiers.contains(KeyModifiers::ALT) => {
                let mut effects = self.leave_search();
                effects.extend(self.normal_key(KeyEvent::new(
                    KeyCode::Char(c),
                    key.modifiers - KeyModifiers::ALT,
                )));
                effects
            }
            KeyCode::Char(c) => {
                self.query.push(c);
                vec![self.query_effect()]
            }
            KeyCode::Backspace => {
                self.query.pop();
                vec![self.query_effect()]
            }
            KeyCode::Enter => {
                self.mode = Mode::Normal;
                Vec::new()
            }
            KeyCode::Esc => self.leave_search(),
            KeyCode::Down => {
                self.move_selection(1);
                Vec::new()
            }
            KeyCode::Up => {
                self.move_selection(-1);
                Vec::new()
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.mode = Mode::Normal;
                self.normal_key(key)
            }
            _ => Vec::new(),
        }
    }

    fn query_effect(&self) -> Effect {
        if self.query.trim().is_empty() {
            Effect::ShowRecent
        } else {
            Effect::Search(self.query.clone())
        }
    }

    fn leave_search(&mut self) -> Vec<Effect> {
        self.mode = Mode::Normal;
        self.clear_query()
    }

    fn clear_query(&mut self) -> Vec<Effect> {
        if self.query.is_empty() {
            return Vec::new();
        }
        self.query.clear();
        vec![Effect::ShowRecent]
    }

    fn normal_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        match key.code {
            KeyCode::Char('q') => return self.quit(),
            KeyCode::Tab => return self.switch_view(self.view.next()),
            KeyCode::BackTab => return self.switch_view(self.view.previous()),
            KeyCode::Char('/') => {
                self.view = View::List;
                self.mode = Mode::Search;
                return Vec::new();
            }
            _ => {}
        }
        match self.view {
            View::List => self.list_key(key),
            View::Detail => self.detail_key(key),
            View::Status => {
                if key.code == KeyCode::Esc {
                    self.view = View::List;
                }
                Vec::new()
            }
        }
    }

    fn list_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.move_selection(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_selection(-1),
            KeyCode::Enter => return self.switch_view(View::Detail),
            KeyCode::Esc => return self.clear_query(),
            KeyCode::Char('c') => {
                return self
                    .selected_memory()
                    .map(|m| Effect::Copy(m.content.clone()))
                    .into_iter()
                    .collect();
            }
            _ => {}
        }
        Vec::new()
    }

    fn detail_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.detail_scroll = self.detail_scroll.saturating_add(1);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.detail_scroll = self.detail_scroll.saturating_sub(1);
            }
            KeyCode::Esc => self.view = View::List,
            KeyCode::Char('c') => {
                return self
                    .detail
                    .as_ref()
                    .map(|d| Effect::Copy(d.memory.content.clone()))
                    .into_iter()
                    .collect();
            }
            _ => {}
        }
        Vec::new()
    }

    fn switch_view(&mut self, view: View) -> Vec<Effect> {
        self.view = view;
        match view {
            View::Detail => {
                let wanted = self.selected_memory().map(|m| m.id);
                let shown = self.detail.as_ref().map(|d| d.memory.id);
                match wanted {
                    Some(id) if shown != Some(id) => vec![Effect::OpenDetail(id)],
                    _ => Vec::new(),
                }
            }
            View::Status if self.status.is_none() => vec![Effect::LoadStatus],
            View::List | View::Status => Vec::new(),
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let last = self.memories.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(delta).min(last);
    }
}
