#[macro_export]
macro_rules! out {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        if let Err(err) = writeln!(std::io::stdout().lock(), $($arg)*)
            && err.kind() == std::io::ErrorKind::BrokenPipe
        {
            std::process::exit(0);
        }
    }};
}

mod bench;
mod doctor;
mod init;
mod kpi;
mod memory;
mod nudge;
mod plan;
mod recall;
mod rules;
mod secret;
mod setup;
mod setup_mcp;
mod setup_plan;
mod setup_rules;
mod skills;
mod sync;
mod tui;
mod update;

use clap::{Parser, Subcommand};
use std::process::ExitCode;

pub const VERSION: &str = concat!(env!("SAI_VERSION"), " (", env!("SAI_COMMIT"), ")");

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error(transparent)]
    Core(#[from] saispace_core::CoreError),
    #[error(transparent)]
    Rules(#[from] saispace_rules::RulesError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Tui(#[from] saispace_tui::TuiError),
    #[error("{0}")]
    Usage(String),
}

pub type CliResult<T> = Result<T, CliError>;

#[derive(Parser)]
#[command(
    name = "sai",
    version = VERSION,
    about = "saispace: reglas verificables y memoria persistente para agentes de IA"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Ejecuta las comprobaciones de .agents/checks sobre el repositorio")]
    Check(rules::CheckArgs),
    #[command(
        about = "Revisa la base de datos, el índice, la clave del vault y los agentes conectados (solo lectura)"
    )]
    Doctor(doctor::DoctorArgs),
    #[command(about = "Comparte la memoria del proyecto por git, sin nube ni claves")]
    #[command(subcommand)]
    Sync(sync::SyncCommand),
    #[command(about = "Exporta la memoria a otros formatos")]
    #[command(subcommand)]
    Export(sync::ExportCommand),
    #[command(
        about = "Fija este repo a un proyecto con .saispace.toml (el nombre sobrevive a clones y renombres)"
    )]
    Init {
        #[arg(help = "Nombre del proyecto (por defecto, la carpeta)")]
        name: Option<String>,
    },
    #[command(about = "Crea, lista o elimina reglas")]
    #[command(subcommand)]
    Rule(rules::RuleCommand),
    #[command(about = "Muestra las reglas y guías que aplican a uno o más ficheros")]
    Context(rules::ContextArgs),
    #[command(about = "Memoria persistente compartida con el MCP y la app")]
    #[command(subcommand)]
    Memory(memory::MemoryCommand),
    #[command(about = "Importa memoria de otras herramientas")]
    #[command(subcommand)]
    Import(ImportCommand),
    #[command(about = "Plan del proyecto en dos niveles: objetivos y tareas")]
    Plan {
        #[command(subcommand)]
        command: Option<plan::PlanCommand>,
    },
    #[command(about = "Claves guardadas: los agentes las usan con permiso, sin ver su valor")]
    #[command(subcommand)]
    Secret(secret::SecretCommand),
    #[command(about = "Skills de .agents/skills para los agentes que no las leen solos")]
    #[command(subcommand)]
    Skills(SkillsCommand),
    #[command(about = "Instala la integración de saispace en un agente")]
    #[command(subcommand)]
    Setup(setup::SetupCommand),
    #[command(about = "Mide calidad y eficiencia de memoria sobre fixtures deterministas")]
    Bench(bench::BenchArgs),
    #[command(about = "Muestra los KPIs diarios de memoria y aprendizaje")]
    Kpi(kpi::KpiArgs),
    #[command(about = "Instala la última versión publicada de sai, el MCP y la app")]
    Update(update::UpdateArgs),
    #[command(about = "Explora memorias, enlaces y estado en la terminal (solo lectura)")]
    Tui,
}

#[derive(Subcommand)]
enum ImportCommand {
    #[command(
        about = "Importa las observaciones y sesiones de engram (igual que `sai memory import-engram`)"
    )]
    Engram(memory::EngramImportArgs),
}

#[derive(Subcommand)]
enum SkillsCommand {
    #[command(
        about = "Enlaza .agents/skills en .claude/skills (Claude Code no lee .agents); no sobrescribe nada"
    )]
    Sync(skills::SyncArgs),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Check(args) => rules::check(&args),
        Command::Doctor(args) => doctor::run(&args),
        Command::Update(args) => update::run(&args),
        Command::Sync(cmd) => sync::sync(&cmd).map(|()| ExitCode::SUCCESS),
        Command::Export(cmd) => sync::export(&cmd).map(|()| ExitCode::SUCCESS),
        Command::Init { name } => init::run(name.as_deref()).map(|()| ExitCode::SUCCESS),
        Command::Rule(cmd) => rules::rule(cmd).map(|()| ExitCode::SUCCESS),
        Command::Context(args) => rules::context(&args).map(|()| ExitCode::SUCCESS),
        Command::Memory(cmd) => memory::run(cmd).map(|()| ExitCode::SUCCESS),
        Command::Import(ImportCommand::Engram(args)) => {
            memory::run(memory::MemoryCommand::ImportEngram(args)).map(|()| ExitCode::SUCCESS)
        }
        Command::Plan { command } => plan::run(command.as_ref()).map(|()| ExitCode::SUCCESS),
        Command::Secret(cmd) => secret::run(cmd),
        Command::Skills(SkillsCommand::Sync(args)) => skills::run(&args),
        Command::Setup(cmd) => setup::run(&cmd),
        Command::Bench(args) => bench::run(&args),
        Command::Kpi(args) => kpi::run(&args).map(|()| ExitCode::SUCCESS),
        Command::Tui => tui::run().map(|()| ExitCode::SUCCESS),
    };
    match result {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(2)
        }
    }
}
