//! `sai tui`: read-only terminal browser for memories, their links and the
//! project's health.

pub mod app;
pub mod data;
pub mod osc52;
pub mod ui;

use app::{App, Effect, Notice};
use crossterm::event::{self, Event};
pub use data::DoctorTarget;
use data::Loader;
use ratatui::Terminal;
use ratatui::backend::Backend;
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum TuiError {
    #[error(transparent)]
    Core(#[from] saispace_core::CoreError),
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("no se pudo dibujar la pantalla: {0}")]
    Draw(String),
    #[error("no hay base de datos en {}; guarda una memoria primero", .0.display())]
    MissingDb(PathBuf),
}

/// Opens the database read-only, takes over the terminal and returns it
/// restored, also when the loop fails or panics.
///
/// # Errors
///
/// Returns an error if the database cannot be read or the terminal fails.
pub fn run(target: DoctorTarget) -> Result<(), TuiError> {
    let loader = Loader::open(target)?;
    let mut app = App::new(loader.project().map(|p| p.name.clone()), loader.recent()?);
    let mut terminal = ratatui::try_init()?;
    let result = event_loop(
        &mut terminal,
        &mut app,
        &loader,
        event::read,
        &mut io::stdout(),
    );
    ratatui::restore();
    result
}

/// Draws, reads one event, applies it; until the app asks to quit.
///
/// # Errors
///
/// Returns an error if drawing or reading an event fails.
pub fn event_loop<B: Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
    loader: &Loader,
    mut next_event: impl FnMut() -> io::Result<Event>,
    clipboard: &mut impl Write,
) -> Result<(), TuiError> {
    while !app.should_quit {
        terminal
            .draw(|frame| ui::draw(frame, app))
            .map_err(|err| TuiError::Draw(err.to_string()))?;
        if let Event::Key(key) = next_event()? {
            for effect in app.handle_key(key) {
                apply(app, loader, effect, clipboard);
            }
        }
    }
    Ok(())
}

fn apply(app: &mut App, loader: &Loader, effect: Effect, clipboard: &mut impl Write) {
    let outcome = match effect {
        Effect::Quit => Ok(()),
        Effect::ShowRecent => loader.recent().map(|m| app.set_memories(m)),
        Effect::Search(query) => loader.search(&query).map(|m| app.set_memories(m)),
        Effect::OpenDetail(id) => loader.detail(id).map(|d| app.set_detail(d)),
        Effect::LoadStatus => loader.status().map(|s| app.set_status(s)),
        Effect::Copy(text) => {
            match osc52::copy(clipboard, &text) {
                Ok(()) => app.notify(Notice::Info("Copiado".to_string())),
                Err(err) => app.notify(Notice::Error(format!("No se pudo copiar: {err}"))),
            }
            Ok(())
        }
    };
    if let Err(err) = outcome {
        app.notify(Notice::Error(err.to_string()));
    }
}
