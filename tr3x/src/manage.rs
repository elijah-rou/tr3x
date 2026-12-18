use anyhow::Result;
use serde_json::Value;
use t3client::env::Env;
use t3client::inbox;
use t3client::projection::{ShellState, ThreadState};

use crate::chat::one_line;
use crate::menu::ThreadActions;
use crate::picker::{Menu, Settings};
use crate::{panel, status, t3};

fn details(
    state: &ThreadState,
    shell: &ShellState,
    thread: &Value,
    config: &Value,
    settings: &Settings,
) -> Vec<String> {
    let project = inbox::project_title(
        Some(shell),
        thread["projectId"].as_str().unwrap_or_default(),
    );
    let mut location = project.to_string();
    if let Some(branch) = thread["branch"].as_str() {
        location.push_str(&format!(" · {branch}"));
    }
    let mut info = settings
        .effort_label(config)
        .into_iter()
        .chain([settings.mode_label()])
        .collect::<Vec<_>>();
    if let Some(ctx) = status::context(&state.projection) {
        let text = ctx
            .left()
            .map(|n| format!("{n}% context left"))
            .unwrap_or_else(|| format!("{} tokens used", status::tokens(ctx.used)));
        info.push(text);
    }
    let mut lines = vec![
        one_line(thread["title"].as_str().unwrap_or("Untitled")),
        location,
        info.join(" · "),
    ];
    let children: Vec<_> = shell
        .threads
        .iter()
        .filter(|t| {
            t["lineage"]["relationshipToParent"] == "subagent"
                && t["lineage"]["parentThreadId"] == state.thread_id()
        })
        .filter_map(|t| {
            let status = inbox::status_label(t, t3::now_ms())?;
            Some(format!(
                "{} · {status}",
                t["title"].as_str().unwrap_or("Subagent")
            ))
        })
        .collect();
    if !children.is_empty() {
        lines.push(format!("↳ {}", children.join("   ·   ")));
    }
    lines
}

pub async fn choose(client: &Env, state: &ThreadState, selection: &panel::Selection) -> Result<()> {
    let actions = ThreadActions::load(client, state).await?;
    let thread = actions.thread();
    let status = inbox::status_label(thread, t3::now_ms()).unwrap_or(if actions.busy() {
        "Active"
    } else {
        "Idle"
    });
    let heading = format!("Thread controls · {status}");
    let lines = details(
        state,
        &actions.shell,
        thread,
        &actions.config,
        &actions.settings,
    );
    let summary: Vec<_> = lines.iter().map(String::as_str).collect();
    let mut menu = Menu::new(actions.rows(), None);
    let Some(at) = selection
        .select(&heading, &summary, &mut menu, "Choose", |_| {
            (&actions.key, actions.run())
        })
        .await?
    else {
        return Ok(());
    };
    actions.apply(&menu.items[at].id).await
}

#[cfg(test)]
mod tests {
    #[test]
    fn control_names_with_arguments_are_still_messages() {
        assert!(crate::actions::handles("controls"));
        assert!(!crate::actions::handles("controls for the search view"));
    }
}
