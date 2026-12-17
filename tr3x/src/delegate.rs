use std::time::Duration;

use anyhow::{Context, Result, ensure};
use crossterm::event::{Event, EventStream, KeyCode, KeyEventKind, KeyModifiers};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use t3client::env::Env;
use t3client::launch::{LaunchRequest, Workspace, title_from_prompt};
use t3client::models::{self, Choice, Plan};
use t3client::projection::ThreadState;

use crate::chat::{BLUE, BOLD, DIM, GREEN, RESET, fit, one_line};
use crate::compose::{Editor, edit, wrap};
use crate::panel::{self, Screen};
use crate::picker::Item;
use crate::term::out;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    name: String,
    instructions: String,
    model: Option<String>,
    effort: Option<String>,
}

fn profiles(extra: Option<Value>) -> Result<Vec<Profile>> {
    let profiles = [
        (
            "Builder",
            "Implement the requested change and verify its behavior. Report the files changed and checks run.",
        ),
        (
            "Reviewer",
            "Review without editing. Report concrete defects with file locations and evidence, ordered by severity.",
        ),
        (
            "Researcher",
            "Investigate without editing. Cite primary sources and distinguish observations from assumptions.",
        ),
        (
            "Designer",
            "Examine the user flow and recommend a design, including accessibility and narrow screens. Do not edit files.",
        ),
        (
            "Tester",
            "Exercise the requested behavior. Report reproducible steps, results and gaps. Do not change tracked files.",
        ),
    ];
    let mut profiles = profiles
        .into_iter()
        .map(|(name, instructions)| Profile {
            name: name.into(),
            instructions: instructions.into(),
            model: None,
            effort: None,
        })
        .collect::<Vec<_>>();
    if let Some(extra) = extra {
        let custom: Vec<Profile> =
            serde_json::from_value(extra).context("Check agentProfiles in tr3x/settings.json")?;
        for profile in custom {
            ensure!(
                !profile.name.is_empty()
                    && profile.name == one_line(&profile.name)
                    && profile.name.chars().count() <= 40
                    && !profile.instructions.trim().is_empty()
                    && !profile
                        .instructions
                        .contains(|c: char| c.is_control() && !c.is_whitespace())
                    && !profiles
                        .iter()
                        .any(|p| p.name.eq_ignore_ascii_case(&profile.name)),
                "Agent profiles need a unique name of up to 40 characters and instructions"
            );
            profiles.push(profile);
        }
    }
    Ok(profiles)
}

impl Profile {
    fn plan(&self, config: &Value, thread: &Value) -> Result<Plan> {
        let runtime = thread["runtimeMode"]
            .as_str()
            .context("Missing thread access level")?;
        let interaction = thread["interactionMode"]
            .as_str()
            .context("Missing thread interaction mode")?;
        let choice = Choice {
            model: self.model.clone(),
            effort: self.effort.clone(),
            runtime_mode: Some(runtime.into()),
            interaction_mode: Some(interaction.into()),
            ..Choice::default()
        };
        let mut plan = models::plan(config, thread, &choice)?;
        let selection = plan
            .model_selection
            .get_or_insert_with(|| thread["modelSelection"].clone());
        ensure!(
            selection["instanceId"].is_string() && selection["model"].is_string(),
            "Choose a model on this thread first"
        );
        plan.runtime_mode = Some(runtime.into());
        plan.interaction_mode = Some(interaction.into());
        Ok(plan)
    }

    fn prompt(&self, task: &str) -> String {
        format!("{}\n\nTask\n{task}", self.instructions.trim())
    }
}

async fn task(name: &str, initial: &str) -> Result<Option<String>> {
    let _screen = Screen::enter()?;
    let _keys = crate::scheme::keys();
    let mut input = EventStream::new();
    let mut editor = Editor::default();
    editor.insert(initial);
    let title = format!("{name} · Describe the task");
    loop {
        let (cols, rows) = crossterm::terminal::size()?;
        let width = usize::from(cols.saturating_sub(4));
        let small = width < 12 || rows < 6;
        let mut frame = String::from("\x1b[?2026h\x1b[?25l\x1b[H\x1b[2J");
        if small {
            frame.push_str(&fit("Enlarge pane · Esc", usize::from(cols)));
        } else {
            editor.width = width;
            let (lines, (row, col)) = wrap(&editor.text, editor.cursor, width);
            let height = usize::from(rows - 4);
            let first = (row + 1).saturating_sub(height);
            frame.push_str(&format!(
                "\x1b[1;3H{BLUE}{BOLD}{}{RESET}",
                fit(&title, width)
            ));
            for (i, line) in lines.iter().skip(first).take(height).enumerate() {
                frame.push_str(&format!("\x1b[{};3H{line}", i + 3));
            }
            let hint = fit("Enter Review   Esc Cancel   Ctrl+J New line", width);
            frame.push_str(&format!(
                "\x1b[{rows};3H{DIM}{hint}{RESET}\x1b[{};{}H\x1b[?25h",
                3 + row - first,
                3 + col
            ));
        }
        frame.push_str("\x1b[?2026l");
        out(&frame);
        match input.next().await.context("Input closed")?? {
            Event::Key(k) if k.kind != KeyEventKind::Release => match k.code {
                KeyCode::Esc => return Ok(None),
                KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok(None);
                }
                _ if small => {}
                KeyCode::Enter if k.modifiers.is_empty() => {
                    let text = editor.string();
                    if !text.trim().is_empty() {
                        return Ok(Some(text.trim().to_owned()));
                    }
                }
                _ => {
                    edit(&mut editor, k);
                }
            },
            Event::Paste(text) if !small => {
                editor.paste(&text.replace("\r\n", "\n").replace('\r', "\n"))
            }
            _ => {}
        }
    }
}

#[derive(Debug, PartialEq)]
struct Parent {
    run: String,
    node: String,
}

fn parent(state: &ThreadState) -> Option<Parent> {
    let run = state.active_run()?;
    if run["status"] != "running" || !state.pending_requests().is_empty() {
        return None;
    }
    Some(Parent {
        run: run["id"].as_str()?.into(),
        node: run["rootNodeId"].as_str()?.into(),
    })
}

fn child_command(
    state: &ThreadState,
    parent: &Parent,
    plan: &Plan,
    title: &str,
    text: &str,
) -> Value {
    json!({
        "type":"delegated_task.request",
        "createdBy":"user","creationSource":"web",
        "parentThreadId":state.thread_id(),"parentRunId":parent.run,"parentNodeId":parent.node,
        "task":plan.message_text(text),"title":title,
        "modelSelection":plan.model_selection,"runtimeMode":plan.runtime_mode,
        "interactionMode":plan.interaction_mode,"completionWake":"always"
    })
}

fn check_target(old: &ThreadState, current: &ThreadState, child: Option<&Parent>) -> Result<()> {
    ensure!(
        [
            "id",
            "projectId",
            "modelSelection",
            "runtimeMode",
            "interactionMode",
            "worktreePath",
            "branch",
            "archivedAt",
            "settledOverride"
        ]
        .iter()
        .all(|&k| old.thread()[k] == current.thread()[k]),
        "Thread settings changed. Review the task again."
    );
    if let Some(expected) = child {
        ensure!(
            parent(current).as_ref() == Some(expected),
            "The active turn changed. No task was started."
        );
    }
    Ok(())
}

enum Destination {
    Child(Parent),
    Separate(Workspace),
}

impl Destination {
    fn summary(&self) -> String {
        match self {
            Self::Child(_) => "Subagent · shared files · reports back to this turn".into(),
            Self::Separate(Workspace::Worktree { base_ref, .. }) => {
                format!("Separate thread · new worktree from {base_ref}")
            }
            Self::Separate(_) => "Separate thread · shared files · no parent link".into(),
        }
    }
}

async fn destination(client: &Env, state: &ThreadState) -> Result<Option<Destination>> {
    let thread = state.thread();
    let branch = thread["branch"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned);
    let folder = match thread["worktreePath"].as_str() {
        Some(path) => Workspace::Existing {
            path: path.into(),
            branch: branch.clone(),
        },
        None => Workspace::Root,
    };
    let mut options = Vec::new();
    let mut summary = Vec::new();
    if let Some(p) = parent(state) {
        options.push((
            "Subagent",
            "Shared files · reports back to this turn".to_string(),
            Destination::Child(p),
        ));
    } else {
        summary.push("A subagent needs a running turn with no pending request.");
    }
    options.push((
        "Separate thread",
        "Same folder · no parent link".into(),
        Destination::Separate(folder),
    ));
    let mut base = branch;
    if base.is_none() {
        let shell = client.shell().await?;
        if let Some(project) = shell
            .projects
            .iter()
            .find(|p| p["id"] == thread["projectId"])
        {
            base = crate::quick::base(client, project).await;
        }
    }
    if let Some(base_ref) = base {
        options.push((
            "New worktree",
            format!("Separate thread · from {base_ref}, committed files only"),
            Destination::Separate(Workspace::Worktree {
                base_ref,
                branch: None,
                start_from_origin: false,
            }),
        ));
    }
    let items = options
        .iter()
        .enumerate()
        .map(|(i, (name, detail, _))| {
            let mut row = Item::new(i.to_string(), *name);
            row.detail = one_line(detail);
            row
        })
        .collect();
    let Some(choice) =
        panel::choose("Where should the agent work?", &summary, items, "Choose").await?
    else {
        return Ok(None);
    };
    Ok(Some(options.swap_remove(choice.parse()?).2))
}

pub async fn choose(client: &Env, state: &ThreadState) -> Result<()> {
    let profiles = profiles(crate::width::settings().and_then(|mut m| m.remove("agentProfiles")))?;
    let items = profiles
        .iter()
        .enumerate()
        .map(|(index, profile)| {
            let mut row = Item::new(index.to_string(), &profile.name);
            row.detail = one_line(&profile.instructions);
            row
        })
        .collect();
    let thread = state.thread();
    let heading = thread["title"].as_str().unwrap_or_default();
    let Some(id) = panel::choose("Choose an agent profile", &[heading], items, "Choose").await?
    else {
        return Ok(());
    };
    let profile = &profiles[id.parse::<usize>()?];
    let plan = profile.plan(&client.server_config().await?, thread)?;
    let Some(destination) = destination(client, state).await? else {
        return Ok(());
    };
    let selection = plan
        .model_selection
        .as_ref()
        .context("Missing agent model")?;
    let model = format!(
        "{} · {} / {}",
        client.name(),
        selection["instanceId"].as_str().unwrap_or_default(),
        selection["model"].as_str().unwrap_or_default()
    );
    let mut modes = format!(
        "{} · {} mode",
        models::runtime_mode_label(plan.runtime_mode.as_deref().unwrap_or_default()),
        plan.interaction_mode.as_deref().unwrap_or_default()
    );
    if let Some(effort) = &profile.effort {
        modes.push_str(&format!(" · {effort} effort"));
    }
    let mut draft = String::new();
    let text = 'edit: loop {
        let Some(input) = task(&profile.name, &draft).await? else {
            return Ok(());
        };
        draft = input;
        let text = profile.prompt(&draft);
        let action = match destination {
            Destination::Child(_) => "Start subagent",
            _ => "Start separate thread",
        };
        loop {
            let rows = vec![
                Item::new("cancel", "Cancel"),
                Item::new("start", action),
                Item::new("review", "Read full prompt…"),
                Item::new("edit", "Edit task…"),
            ];
            let review = format!("Start a task · {}", profile.name);
            let where_to = destination.summary();
            let choice = panel::choose(
                &review,
                &[heading, &model, &modes, &where_to, &draft],
                rows,
                "Choose",
            )
            .await?;
            match choice.as_deref() {
                Some("start") => break 'edit text,
                Some("review") => {
                    crate::inspect::read(&review, &plan.message_text(&text), false).await?
                }
                Some("edit") => continue 'edit,
                _ => return Ok(()),
            }
        }
    };
    let title = title_from_prompt(&format!("{} · {}", profile.name, one_line(&draft)));
    let result = start(client, state, destination, &title, &text, &plan).await;
    let message = match result {
        Ok(message) => message,
        Err(err) => {
            let note = format!(
                "{err:#}\n\nCheck /agents before retrying. Press C to copy this view.\n\n{draft}"
            );
            crate::inspect::read("Could not confirm the task", &note, false).await?;
            return Err(err);
        }
    };
    out(&format!("\r\n  {GREEN}✓ {message}{RESET} · /agents"));
    tokio::time::sleep(Duration::from_millis(900)).await;
    Ok(())
}

async fn start(
    client: &Env,
    state: &ThreadState,
    destination: Destination,
    title: &str,
    text: &str,
    plan: &Plan,
) -> Result<&'static str> {
    let thread = state.thread();
    let fresh = client.thread(state.thread_id(), true).await?;
    match destination {
        Destination::Child(parent) => {
            check_target(state, &fresh, Some(&parent))?;
            client
                .dispatch(child_command(&fresh, &parent, plan, title, text))
                .await?;
            Ok("T3 accepted the subagent")
        }
        Destination::Separate(workspace) => {
            check_target(state, &fresh, None)?;
            let project = thread["projectId"].as_str().context("Missing project")?;
            let request = LaunchRequest::new(client, project, text, Some(title), plan, workspace)?;
            client.launch_thread(&request).await?;
            Ok("T3 accepted the separate thread")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running() -> ThreadState {
        ThreadState::from_snapshot(&json!({"projection":{
            "thread":{"id":"t","projectId":"p","modelSelection":{"instanceId":"codex","model":"m","options":[{"id":"effort","value":"low"}]},"runtimeMode":"approval-required","interactionMode":"plan"},
            "runs":[{"id":"run","rootNodeId":"node","ordinal":3,"status":"running"}]
        }})).unwrap()
    }

    #[test]
    fn child_attaches_to_the_run_in_the_projection_and_keeps_access_and_model() {
        let state = running();
        let profile = &profiles(None).unwrap()[1];
        let plan = profile.plan(&json!({}), state.thread()).unwrap();
        let command = child_command(
            &state,
            &parent(&state).unwrap(),
            &plan,
            "Review",
            &profile.prompt("Look at tests"),
        );
        assert_eq!(command["parentRunId"], "run");
        assert_eq!(command["parentNodeId"], "node");
        assert_eq!(command["parentThreadId"], "t");
        assert_eq!(command["createdBy"], "user");
        assert_eq!(command["modelSelection"], state.thread()["modelSelection"]);
        assert_eq!(command["runtimeMode"], "approval-required");
        assert_eq!(command["interactionMode"], "plan");
        assert!(command.get("workspaceStrategy").is_none());
        assert!(
            command["task"]
                .as_str()
                .unwrap()
                .ends_with("\n\nTask\nLook at tests")
        );
    }

    #[test]
    fn rejects_stale_runs_access_changes_and_pending_input() {
        let state = running();
        let mut updated = state.clone();
        let original = parent(&state).unwrap();
        updated.projection["runs"][0]["id"] = json!("other");
        assert!(check_target(&state, &updated, Some(&original)).is_err());
        updated.projection["runs"][0]["status"] = json!("completed");
        assert!(parent(&updated).is_none());
        updated = state.clone();
        updated
            .projection
            .insert("runtimeRequests".into(), json!([{"status":"pending"}]));
        assert!(parent(&updated).is_none());
        updated.projection["thread"]["runtimeMode"] = json!("full-access");
        assert!(check_target(&state, &updated, None).is_err());
    }

    #[test]
    fn custom_profiles_cannot_replace_roles_change_access_or_hide_an_unknown_model() {
        for invalid in [
            json!({"name":"Reviewer","instructions":"replace"}),
            json!({"name":"Other","instructions":"x","runtimeMode":"full-access"}),
            json!({"name":"A\nB","instructions":"x"}),
            json!({"name":"Missing","instructions":"  "}),
        ] {
            assert!(profiles(Some(json!([invalid]))).is_err());
        }
        let profiles = profiles(Some(
            json!([{"name":"Docs","instructions":"Write a guide","model":"docs/guide"}]),
        ))
        .unwrap();
        let profile = profiles.last().unwrap();
        let state = running();
        assert!(profile.plan(&json!({}), state.thread()).is_err());
        let config =
            json!({"providers":[{"instanceId":"docs","models":[{"slug":"guide","name":"Guide"}]}]});
        let plan = profile.plan(&config, state.thread()).unwrap();
        assert_eq!(plan.model_selection.unwrap()["model"], "guide");
        assert_eq!(plan.runtime_mode.as_deref(), Some("approval-required"));
    }
}
