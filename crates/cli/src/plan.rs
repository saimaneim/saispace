//! `sai plan`: el plan del proyecto en dos niveles (metas → tareas).

use crate::{CliError, CliResult};
use clap::Subcommand;
use saispace_core::models::{
    ActionKind, Actor, CreateTaskInput, EntityKind, GoalStatus, PlanFilter, RecordActivityInput,
    TaskStatus, UpdateGoalInput, UpdateTaskInput,
};
use saispace_core::{Db, default_db_path, short_id};

#[derive(Subcommand)]
pub enum PlanCommand {
    #[command(about = "Create a goal (milestone) and, with --task, its task breakdown")]
    Goal {
        #[arg(help = "Goal title")]
        title: String,
        #[arg(help = "When it counts as done", long)]
        criteria: Option<String>,
        #[arg(help = "Breakdown task (repeatable)", long = "task", num_args = 0..)]
        tasks: Vec<String>,
    },
    #[command(about = "Create a task, optionally inside a goal")]
    Task {
        #[arg(help = "Task title")]
        title: String,
        #[arg(help = "Goal id (full or the last 8 digits)", long)]
        goal: Option<String>,
    },
    #[command(about = "Mark a task as done")]
    Done {
        #[arg(help = "Task id (full or the last 8 digits)")]
        id: String,
    },
    #[command(about = "Complete a goal")]
    Complete {
        #[arg(help = "Goal id (full or the last 8 digits)")]
        id: String,
    },
}

fn actor() -> Actor {
    Actor::Agent {
        name: saispace_core::detect_agent_name("sai-cli"),
    }
}

fn status_label(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Todo => "todo",
        TaskStatus::InProgress => "in progress",
        TaskStatus::Blocked => "blocked",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
    }
}

/// # Errors
///
/// Returns an error if the database cannot be opened or a command fails.
pub fn run(command: Option<&PlanCommand>) -> CliResult<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(run_async(command))
}

async fn run_async(command: Option<&PlanCommand>) -> CliResult<()> {
    let db_path = default_db_path()?;
    let db = Db::open(&db_path).await?;
    match command {
        None => show_plan(&db).await?,
        Some(PlanCommand::Goal {
            title,
            criteria,
            tasks,
        }) => create_goal(&db, title, criteria.clone(), tasks.clone()).await?,
        Some(PlanCommand::Task { title, goal }) => create_task(&db, title, goal.as_deref()).await?,
        Some(PlanCommand::Done { id }) => complete_task(&db, id).await?,
        Some(PlanCommand::Complete { id }) => complete_goal(&db, id).await?,
    }
    Ok(())
}

async fn show_plan(db: &Db) -> CliResult<()> {
    let project = crate::memory::current_project(db, false).await?;
    let Some(project) = project else {
        return Err(CliError::Usage(
            "this directory is not a project: cd into the project folder".to_string(),
        ));
    };
    let plan = db.get_plan(project.id, PlanFilter::Active).await?;
    if plan.goals.is_empty() && plan.loose_tasks.is_empty() {
        crate::out!("No active plan in {}.", project.name);
        crate::out!("create one with `sai plan goal \"…\"` or `sai plan task \"…\"`");
        return Ok(());
    }
    crate::out!(
        "{}",
        crate::style::heading(format!("# {} plan", project.name))
    );
    for goal in &plan.goals {
        crate::out!(
            "\n## {} {}/{} {}",
            short_id(goal.goal.id),
            goal.done,
            goal.total,
            goal.goal.title
        );
        if let Some(criteria) = &goal.goal.criteria {
            crate::out!("   done when: {criteria}");
        }
        for task in &goal.tasks {
            crate::out!(
                "   - {} [{}] {}",
                short_id(task.id),
                status_label(task.status),
                task.title
            );
        }
    }
    if !plan.loose_tasks.is_empty() {
        crate::out!("{}", crate::style::heading("\n## Loose tasks"));
        for task in &plan.loose_tasks {
            crate::out!(
                "   - {} [{}] {}",
                short_id(task.id),
                status_label(task.status),
                task.title
            );
        }
    }
    Ok(())
}

async fn create_goal(
    db: &Db,
    title: &str,
    criteria: Option<String>,
    tasks: Vec<String>,
) -> CliResult<()> {
    let project = crate::memory::current_project(db, true).await?;
    let Some(project) = project else {
        return Err(CliError::Usage(
            "this directory is not a project ($HOME or ~/Dev?): cd into the project folder"
                .to_string(),
        ));
    };
    let created = db
        .create_goal_with_tasks(project.id, title.to_string(), criteria, &tasks)
        .await?;
    db.record_activity(RecordActivityInput {
        project_id: Some(project.id),
        actor: actor(),
        action: ActionKind::Create,
        entity: EntityKind::Goal,
        entity_id: Some(created.goal.id),
        details: Some(serde_json::json!({
            "title": created.goal.title,
            "tasks": created.tasks.len(),
        })),
    })
    .await?;
    crate::out!(
        "goal {} \"{}\" created ({} {})",
        short_id(created.goal.id),
        created.goal.title,
        created.tasks.len(),
        if created.tasks.len() == 1 {
            "task"
        } else {
            "tasks"
        }
    );
    for task in &created.tasks {
        crate::out!("   - {} {}", short_id(task.id), task.title);
    }
    Ok(())
}

async fn create_task(db: &Db, title: &str, goal: Option<&str>) -> CliResult<()> {
    let (project_id, goal_id) = if let Some(raw) = goal {
        let goal_id = db.resolve_goal_id(raw).await?;
        let goal = db
            .get_goal(goal_id)
            .await?
            .ok_or(saispace_core::CoreError::NotFound {
                entity: "Goal",
                id: goal_id,
            })?;
        (goal.project_id, Some(goal_id))
    } else {
        let project = crate::memory::current_project(db, true).await?;
        let Some(project) = project else {
            return Err(CliError::Usage(
                "this directory is not a project ($HOME or ~/Dev?): cd into the project folder"
                    .to_string(),
            ));
        };
        (project.id, None)
    };
    let task = db
        .create_task(CreateTaskInput {
            project_id,
            title: title.to_string(),
            priority: None,
            goal_id,
        })
        .await?;
    db.record_activity(RecordActivityInput {
        project_id: Some(project_id),
        actor: actor(),
        action: ActionKind::Create,
        entity: EntityKind::Task,
        entity_id: Some(task.id),
        details: None,
    })
    .await?;
    if let Some(goal_id) = goal_id {
        crate::out!(
            "task {} \"{}\" created (goal {})",
            short_id(task.id),
            task.title,
            short_id(goal_id)
        );
    } else {
        crate::out!("task {} \"{}\" created", short_id(task.id), task.title);
    }
    Ok(())
}

async fn complete_task(db: &Db, raw: &str) -> CliResult<()> {
    let id = db.resolve_task_id(raw).await?;
    let updated = db
        .update_task(
            id,
            UpdateTaskInput {
                status: Some(TaskStatus::Done),
                ..Default::default()
            },
        )
        .await?;
    db.record_activity(RecordActivityInput {
        project_id: Some(updated.task.project_id),
        actor: actor(),
        action: ActionKind::Update,
        entity: EntityKind::Task,
        entity_id: Some(updated.task.id),
        details: Some(serde_json::json!({ "status": "done" })),
    })
    .await?;
    crate::out!(
        "task {} \"{}\" completed",
        short_id(updated.task.id),
        updated.task.title
    );
    if let Some(progress) = updated.goal_progress
        && progress.goal_done
    {
        crate::out!(
            "every task of goal {} is done! complete it with: sai plan complete {}",
            short_id(progress.goal_id),
            short_id(progress.goal_id)
        );
    }
    Ok(())
}

async fn complete_goal(db: &Db, raw: &str) -> CliResult<()> {
    let id = db.resolve_goal_id(raw).await?;
    // Completing a goal with open tasks hid them from the active plan: they
    // stayed todo forever and nothing pointed at them.
    let goal = db
        .get_goal(id)
        .await?
        .ok_or(saispace_core::CoreError::NotFound { entity: "goal", id })?;
    let plan = db.get_plan(goal.project_id, PlanFilter::Active).await?;
    if let Some(entry) = plan.goals.iter().find(|g| g.goal.id == id) {
        let open: Vec<&str> = entry
            .tasks
            .iter()
            // A cancelled task is closed: it must not keep the goal open.
            .filter(|t| !matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled))
            .map(|t| t.title.as_str())
            .collect();
        if !open.is_empty() {
            return Err(CliError::Usage(format!(
                "goal {} still has {} open task(s): {} — finish them with `sai plan done <id>` first",
                short_id(id),
                open.len(),
                open.join(", ")
            )));
        }
    }
    let goal = db
        .update_goal(
            id,
            UpdateGoalInput {
                status: Some(GoalStatus::Completed),
                ..Default::default()
            },
        )
        .await?;
    db.record_activity(RecordActivityInput {
        project_id: Some(goal.project_id),
        actor: actor(),
        action: ActionKind::Update,
        entity: EntityKind::Goal,
        entity_id: Some(goal.id),
        details: Some(serde_json::json!({ "status": "completed" })),
    })
    .await?;
    crate::out!("goal {} \"{}\" completed", short_id(goal.id), goal.title);
    Ok(())
}
