use serde_json::{Value, json};

use super::{Preference, Target, clean};
use crate::pick::Field;
use crate::picker::Settings;
use crate::{reply, state, status, tabs, update, width};

fn labels(items: Vec<crate::picker::Item>) -> Vec<(Value, String)> {
    let multiple_providers = items
        .windows(2)
        .any(|pair| pair[0].section != pair[1].section);
    items
        .into_iter()
        .map(|i| {
            let label = match i.section {
                Some(name) if multiple_providers => format!("{} · {name}", i.label),
                _ => i.label,
            };
            (Value::String(i.id), clean(&label))
        })
        .collect()
}

pub(super) fn thread(settings: &Settings, live: &Settings, config: &Value) -> Vec<Preference> {
    [
        (Field::Model, "Model"),
        (Field::Effort, "Effort"),
        (Field::Access, "Access"),
    ]
    .into_iter()
    .filter_map(|(field, title)| {
        let source = if field == Field::Access {
            live
        } else {
            settings
        };
        let (mut items, current) = source.menu(field, config, &Default::default());
        if field == Field::Effort
            && let Some(descriptor) = settings
                .model_entry(config)
                .and_then(t3client::models::effort_descriptor)
        {
            items.retain(|item| !t3client::models::prompt_injected(descriptor, &item.id));
        }
        let options = labels(items);
        (!options.is_empty()).then(|| Preference {
            target: Target::Thread(field),
            title,
            current: json!(current),
            options,
        })
    })
    .collect()
}

fn switch() -> Vec<(Value, String)> {
    vec![(json!(true), "On".into()), (json!(false), "Off".into())]
}

fn choices(values: &[(&str, &str)]) -> Vec<(Value, String)> {
    values
        .iter()
        .map(|(value, label)| (json!(value), (*label).to_owned()))
        .collect()
}

pub(super) fn shared(config: &Value) -> Vec<Preference> {
    let settings = &config["settings"];
    let mut prefs = vec![];
    let mut add = |key: &'static str, title, options: Vec<(Value, String)>| {
        if let Some(current) = settings.get(key) {
            prefs.push(Preference {
                target: Target::Shared(key),
                title,
                current: current.clone(),
                options,
            });
        }
    };
    if let Some(current) = settings.get("defaultModelSelection")
        && (current.is_null()
            || (current["instanceId"].is_string() && current["model"].is_string()))
    {
        let mut options = vec![(Value::Null, "Use T3 default".into())];
        let (items, _) = Settings::default().menu(Field::Model, config, &Default::default());
        for (id, label) in labels(items) {
            let Some((instance, model)) = id.as_str().and_then(|s| s.split_once('/')) else {
                continue;
            };
            if matches!(instance, "" | "?") || matches!(model, "" | "?") {
                continue;
            }
            let value = if current["instanceId"] == instance && current["model"] == model {
                current.clone()
            } else {
                json!({"instanceId":instance, "model":model})
            };
            options.push((value, label));
        }
        add("defaultModelSelection", "Default model", options);
    }
    if settings["promptSuggestionsEnabled"].is_boolean() {
        add("promptSuggestionsEnabled", "Prompt suggestions", switch());
    }
    if matches!(
        settings["responseStreamingMode"].as_str(),
        Some("turn" | "paragraph")
    ) {
        add(
            "responseStreamingMode",
            "Show responses",
            choices(&[("paragraph", "By paragraph"), ("turn", "After each turn")]),
        );
    }
    if settings["sidebarAutoSettleAfterDays"]
        .as_u64()
        .is_some_and(|n| (1..=90).contains(&n))
    {
        let options = (1..=90)
            .map(|n| {
                (
                    json!(n),
                    if n == 1 {
                        "1 day".into()
                    } else {
                        format!("{n} days")
                    },
                )
            })
            .collect();
        add("sidebarAutoSettleAfterDays", "Auto-settle after", options);
    }
    for (key, title) in [
        (
            "newWorktreesStartFromOrigin",
            "Start new worktrees from origin",
        ),
        ("enableProviderUpdateChecks", "Check for provider updates"),
        (
            "autoUpdateProviders",
            "Install provider updates automatically",
        ),
        ("keepAwakeWhileAgentsWork", "Keep awake while working"),
    ] {
        if settings[key].is_boolean() {
            add(key, title, switch());
        }
    }
    if matches!(
        settings["backgroundActivityProfile"].as_str(),
        Some("balanced" | "battery-saver" | "performance")
    ) {
        add(
            "backgroundActivityProfile",
            "Background activity",
            choices(&[
                ("battery-saver", "Battery saver"),
                ("balanced", "Balanced"),
                ("performance", "Performance"),
            ]),
        );
    }
    prefs
}

pub(super) fn local() -> Vec<Preference> {
    let mut prefs = vec![];
    let mut add = |key, title, current, options| {
        prefs.push(Preference {
            target: Target::Local(key),
            title,
            current,
            options,
        });
    };
    let (width, source) = width::current();
    let mut widths = choices(&[
        ("comfortable", "Comfortable"),
        ("wide", "Wide"),
        ("full", "Full width"),
    ]);
    widths.insert(
        0,
        (
            Value::Null,
            if source == "tr3x" {
                "Follow T3 Code".into()
            } else {
                format!("Follow T3 Code · {}", width.name())
            },
        ),
    );
    let current = if source == "tr3x" {
        let value = width.to_json();
        if value.is_number() {
            widths.push((value.clone(), width.name()));
        }
        value
    } else {
        Value::Null
    };
    add("chatWidth", "Chat width", current, widths);
    add(
        "statusLine",
        "Status line",
        if status::current() {
            json!("on")
        } else {
            Value::Null
        },
        vec![(json!("on"), "On".into()), (Value::Null, "Off".into())],
    );
    add(
        "details",
        "Finished turns",
        if width::details() {
            json!(true)
        } else {
            Value::Null
        },
        vec![
            (json!(true), "Show details".into()),
            (Value::Null, "Fold details".into()),
        ],
    );
    add(
        "reply",
        "Reply layout",
        if reply::own_pane() {
            json!("pane")
        } else {
            Value::Null
        },
        vec![
            (Value::Null, "Inline".into()),
            (json!("pane"), "Separate pane".into()),
        ],
    );
    let budget = tabs::budget();
    let mut counts = vec![(json!("all"), "All".into())];
    let current = budget.open.map_or(json!("all"), Value::from);
    for count in [0, 5, 10, 20, 50] {
        counts.push((json!(count), count.to_string()));
    }
    if let Some(n) = budget.open
        && !counts.iter().any(|(v, _)| v == &current)
    {
        counts.push((current.clone(), n.to_string()));
    }
    add("openTabs", "Idle tabs to keep", current, counts);
    let mut ages = choices(&[
        ("off", "Never"),
        ("1d", "1 day"),
        ("3d", "3 days"),
        ("1w", "1 week"),
        ("2w", "2 weeks"),
    ]);
    let current = budget
        .idle
        .map(tabs::say_duration)
        .unwrap_or_else(|| "off".into());
    if !ages.iter().any(|(v, _)| v == &current) {
        ages.push((json!(current), current.clone()));
    }
    add("openTabsIdle", "Park idle tabs after", json!(current), ages);
    if state::INSTALLATION.get().is_some() {
        prefs.push(Preference {
            target: Target::ManualUpdate,
            title: "TR3X updates",
            current: Value::Null,
            options: vec![],
        });
    } else {
        let value = match update::mode() {
            update::Mode::Auto => "auto",
            update::Mode::Notify => "notify",
            update::Mode::Off => "off",
        };
        add(
            "updates",
            "TR3X updates",
            json!(value),
            choices(&[
                ("auto", "Automatic"),
                ("notify", "Notify me"),
                ("off", "Off"),
            ]),
        );
    }
    prefs
}
