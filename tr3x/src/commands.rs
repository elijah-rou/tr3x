use anyhow::Result;
use t3client::env::Env;
use t3client::projection::ThreadState;

use crate::menu::ThreadActions;
use crate::panel;
use crate::picker::{Item, Menu, Trailing};

fn commands(mut rows: Vec<Item>) -> Menu {
    if panel::View::find("controls").is_some() {
        let mut controls = Item::new("controls", "Thread controls…");
        controls.trailing = Trailing::Shortcut("Ctrl+D");
        rows.push(controls);
    }
    rows.push(Item::new("find", "Find thread…"));
    rows.sort_by_key(|row| match row.id.as_str() {
        "settings" => 0,
        "inspect" => 1,
        "copy" => 2,
        "agents" => 3,
        "controls" => 4,
        "find" => 5,
        _ => 6,
    });
    for row in &mut rows {
        let (name, icon) = match row.id.as_str() {
            "settings" => ("Settings…", "gear"),
            "agents" => ("Agents dashboard…", "folder"),
            "inspect" => ("Inspect turns…", "code"),
            "copy" => ("Copy…", "document"),
            "find" => ("Find thread…", "folder"),
            "model" => ("Model, effort and access…", "star"),
            "snooze" => ("Snooze thread…", "clock"),
            "controls" => ("Thread controls…", "terminal"),
            "open" | "link" => (row.label.as_str(), "link"),
            "pr" | "fork" => (row.label.as_str(), "branch"),
            _ => (row.label.as_str(), "tag"),
        };
        row.label = name.into();
        row.detail.clear();
        row.rex_icon = Some(icon);
    }
    let mut menu = Menu::new(rows, None);
    menu.search_prefix = "T3";
    menu.fuzzy = true;
    menu
}

pub async fn choose(client: &Env, state: &ThreadState, selection: &panel::Selection) -> Result<()> {
    let actions = ThreadActions::load(client, state).await?;
    let mut menu = commands(actions.rows());
    let Some(at) = selection
        .select("T3 Commands", &[], &mut menu, "Open", |_| {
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
    use super::*;
    use crate::menu::actions;
    use serde_json::json;
    use t3client::inbox::Capabilities;
    #[test]
    fn command_search_respects_activity_and_exposes_one_dashboard() {
        let caps = Capabilities {
            settlement: true,
            snooze: true,
        };
        let mut menu = commands(actions(&json!({}), true, caps, "Fast"));
        assert!(menu.items.iter().all(|item| !item.label.starts_with("T3 ")));
        for (query, id) in [
            ("settings", "settings"),
            ("inspect", "inspect"),
            ("t3 settings", "settings"),
            ("T3 Inspect", "inspect"),
            ("agents", "agents"),
            ("t3 dashboard", "agents"),
            ("t3 stop", "stop"),
            ("t3 ctrls", "controls"),
        ] {
            menu.filter = query.into();
            let hits = menu.shown();
            if id != "stop" && panel::View::find(id).is_none() {
                assert!(hits.is_empty(), "{query}");
                continue;
            }
            assert_eq!(hits.len(), 1, "{query}");
            assert_eq!(menu.items[hits[0]].id, id);
        }
        for query in [
            "settle", "archive", "visual", "delegate", "approve", "delete", "rex", "shift",
        ] {
            menu.filter = query.into();
            assert!(menu.shown().is_empty(), "{query}");
        }
    }
}
