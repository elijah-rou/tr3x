use serde_json::{Map, Value, json};

use super::{Preference, Target, clean};
use crate::pick::Field;
use crate::picker::{Item, Settings};
use crate::{reply, status, tabs, update, width};

fn labels(items: Vec<Item>) -> Vec<(Value, String)> {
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
        if field == Field::Effort {
            retain_reasoning(settings, config, &mut items);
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

fn choices(values: &[(&str, &str)]) -> Vec<(Value, String)> {
    values
        .iter()
        .map(|(value, label)| (json!(value), (*label).to_owned()))
        .collect()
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
    prefs
}

fn retain_reasoning(settings: &Settings, config: &Value, items: &mut Vec<Item>) {
    if let Some(descriptor) = settings
        .model_entry(config)
        .and_then(t3client::models::effort_descriptor)
    {
        items.retain(|item| {
            !item.id.is_empty() && !t3client::models::prompt_injected(descriptor, &item.id)
        });
    }
}

fn available_models(config: &Value) -> Vec<Item> {
    let (mut models, _) = Settings::default().menu(Field::Model, config, &Default::default());
    models.retain(|m| {
        m.id.split_once('/').is_some_and(|(instance, slug)| {
            !matches!(instance, "" | "?") && !matches!(slug, "" | "?")
        })
    });
    models
}

fn reasoning(
    config: &Value,
    local: &Map<String, Value>,
    settings: &Settings,
) -> (Vec<Item>, Option<String>) {
    let id = format!("{}/{}", settings.instance, settings.model);
    let mut items = crate::picker::effort_items(config, settings);
    retain_reasoning(settings, config, &mut items);
    let saved = local
        .get("reasoningByModel")
        .and_then(|levels| levels.get(&id))
        .and_then(Value::as_str)
        .filter(|&level| items.iter().any(|item| item.id == level));
    (items, saved.map(str::to_owned))
}

pub(crate) fn new_thread_selection(config: &Value, local: &Map<String, Value>) -> Option<Settings> {
    let id = local.get("defaultModel")?.as_str()?;
    if !available_models(config).iter().any(|model| model.id == id) {
        return None;
    }
    model_defaults(config, local, id)
}

pub(crate) fn model_defaults(
    config: &Value,
    local: &Map<String, Value>,
    id: &str,
) -> Option<Settings> {
    let (instance, slug) = id.split_once('/')?;
    let mut settings = Settings::of_thread(
        config,
        &json!({"modelSelection":{"instanceId":instance,"model":slug}}),
    );
    if let Some(level) = reasoning(config, local, &settings).1 {
        settings.effort = Some(level);
    }
    Some(settings)
}

pub(super) fn new_threads(config: &Value, local: &Map<String, Value>) -> Vec<Preference> {
    let mut options = labels(available_models(config));
    let model = local.get("defaultModel").and_then(Value::as_str);
    let available = model.filter(|id| options.iter().any(|(v, _)| v == id));
    options.insert(0, (Value::Null, "Follow T3 Code".into()));
    let mut prefs = vec![Preference {
        target: Target::Local("defaultModel"),
        title: "Default model",
        current: json!(model),
        options,
    }];
    let Some(id) = available else { return prefs };
    let mut settings = Settings::default();
    settings.set_model(config, id);
    let (items, saved) = reasoning(config, local, &settings);
    if !items.is_empty() {
        let mut options = labels(items);
        options.insert(0, (Value::Null, "Model default".into()));
        prefs.push(Preference {
            target: Target::Reasoning(id.into()),
            title: "Default reasoning",
            current: json!(saved),
            options,
        });
    }
    prefs
}
