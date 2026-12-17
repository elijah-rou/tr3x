mod access;
mod preferences;
#[cfg(test)]
mod tests;

use std::hash::{DefaultHasher, Hash, Hasher};

use anyhow::{Context, Result, ensure};
use serde_json::Value;
use t3client::env::Env;
use t3client::projection::ThreadState;

use crate::chat::{fit, one_line};
use crate::pick::{self, Field};
use crate::picker::{Item, Settings};
use crate::{draft, panel, state, t3, update, width};

pub use access::{Access, manage};

const STALE: &str = "These settings changed. Open Settings again.";

#[derive(Clone, Copy, Hash, PartialEq)]
enum Target {
    Thread(Field),
    Local(&'static str),
    Shared(&'static str),
    ManualUpdate,
}

struct Preference {
    target: Target,
    title: &'static str,
    current: Value,
    options: Vec<(Value, String)>,
}

impl Preference {
    fn value(&self) -> &str {
        if self.target == Target::ManualUpdate {
            return "Manual";
        }
        self.options
            .iter()
            .find(|(value, _)| value == &self.current)
            .map_or("Custom", |(_, label)| label.as_str())
    }

    fn confirm(&self) -> Option<&'static str> {
        match self.target {
            Target::Shared("backgroundActivityProfile") => {
                Some("Changes Git fetch and provider check intervals for everyone")
            }
            Target::Shared(_) => Some("Affects everyone using this T3 server"),
            Target::Thread(Field::Access) => Some("Changes permissions for this thread"),
            Target::Local("openTabs" | "openTabsIdle") => {
                Some("Parked threads stay in T3 Code and Find Thread")
            }
            Target::Local("reply") => Some("Rebuilds the chat layout in this installation"),
            Target::Local("updates") => Some("Changes how TR3X installs new releases"),
            _ => None,
        }
    }
}

struct Page {
    title: String,
    hint: String,
    rows: Vec<Item>,
}

impl Page {
    fn new(title: &str, hint: &str, rows: Vec<Item>) -> Self {
        Self {
            title: clean(title),
            hint: one_line(hint),
            rows,
        }
    }

    fn prompt(&self) -> Option<String> {
        panel::palette_prompt(
            &self.title,
            &[&self.hint],
            &self.rows,
            "Choose",
            |i, row| {
                if row.id == "done" {
                    row.id.clone()
                } else {
                    format!("{i}:{}", row.id)
                }
            },
        )
    }
}

fn clean(value: &str) -> String {
    fit(&one_line(value), 74)
}

fn row(id: impl Into<String>, label: &str, detail: &str) -> Item {
    let mut item = Item::new(id, clean(label));
    item.detail = one_line(detail);
    item
}

fn key(parent: &str, identity: impl Hash) -> String {
    let mut hash = DefaultHasher::new();
    identity.hash(&mut hash);
    format!("{parent}/{:016x}", hash.finish())
}

fn product() -> &'static str {
    if state::preview() {
        "TR3X Preview"
    } else {
        "TR3X"
    }
}

struct Menu<'a> {
    machine: &'a str,
    thread: &'a str,
    name: String,
    writable: bool,
    local: bool,
    busy: bool,
    config: Value,
    settings: Settings,
    live: Settings,
}

enum Step {
    Show(Page),
    Save(Preference, Value, String),
}

impl Menu<'_> {
    fn home(&self) -> Page {
        let scope = if self.writable { "Shared" } else { "Read only" };
        let title = if state::preview() {
            "Settings · Preview"
        } else {
            "Settings"
        };
        Page::new(
            title,
            "Choose what to change",
            vec![
                row("thread", "Thread", &self.settings.summary(&self.config, 54)),
                row("shared", "T3 Code", &format!("{} · {scope}", self.name)),
                row("local", product(), "Display, Reply, idle tabs and updates"),
                row(
                    "connections",
                    "Connections",
                    &format!("Current machine · {}", self.name),
                ),
            ],
        )
    }

    fn connections(&self) -> Page {
        let hub = t3::hub();
        let mut rows = vec![];
        for env in hub.envs() {
            let location = if env.is_local() {
                "Rex host"
            } else {
                "Paired machine"
            };
            let active = if env.id() == self.machine {
                "Current · "
            } else {
                ""
            };
            let name = if env.name().is_empty() {
                "This machine"
            } else {
                env.name()
            };
            let id = env.id().chars().take(8).collect::<String>();
            rows.push(row("home", name, &format!("{active}{location} · {id}")));
        }
        rows.push(row("home", "Back to Settings", ""));
        Page::new(
            "Connections",
            "The thread determines the active T3 machine",
            rows,
        )
    }

    fn resolve(&self, choice: &str) -> Result<Step> {
        let mut path = choice.split('/');
        let scope = path.next().context(STALE)?;
        let (title, hint, prefs) = match scope {
            "home" if choice == "home" => return Ok(Step::Show(self.home())),
            "connections" if choice == "connections" => return Ok(Step::Show(self.connections())),
            "thread" => (
                "Thread".into(),
                if self.busy {
                    "Model and effort apply to the next message"
                } else {
                    "Only this thread in T3 Code and Rex"
                },
                preferences::thread(&self.settings, &self.live, &self.config),
            ),
            "shared" => (
                format!("T3 Code · {}", self.name),
                if self.writable {
                    "Shared by all clients of this T3 server"
                } else {
                    "Read only · Select a setting for access details"
                },
                preferences::shared(&self.config),
            ),
            "local" => (
                product().into(),
                "Only this installation on the Rex host",
                preferences::local(),
            ),
            _ => anyhow::bail!(STALE),
        };
        let context = (
            self.machine,
            self.thread,
            state::preview(),
            self.name.as_str(),
        );
        let field_id = |p: &Preference| {
            let thread = (scope == "thread").then_some((&self.settings, &self.live, self.busy));
            key(scope, (context, thread, p.target, &p.current))
        };
        let Some(field) = path.next() else {
            let mut rows = prefs
                .iter()
                .map(|p| row(field_id(p), p.title, p.value()))
                .collect::<Vec<_>>();
            if rows.is_empty() {
                rows.push(row(
                    "home",
                    "No settings available",
                    "Check your T3 Code version and connection",
                ));
            }
            rows.push(row("home", "Back to Settings", ""));
            return Ok(Step::Show(Page::new(&title, hint, rows)));
        };
        let field_id_wanted = format!("{scope}/{field}");
        let pref = prefs
            .into_iter()
            .find(|p| field_id(p) == field_id_wanted)
            .context(STALE)?;
        let Some(option) = path.next() else {
            return Ok(Step::Show(self.options(
                scope,
                &title,
                &field_id_wanted,
                &pref,
            )));
        };
        ensure!(
            scope != "shared" || self.writable,
            "T3 Code settings are read only"
        );
        ensure!(
            pref.target != Target::Thread(Field::Access) || !self.busy,
            STALE
        );
        let selected = format!("{field_id_wanted}/{option}");
        let (next, label) = pref
            .options
            .iter()
            .find(|(v, l)| key(&field_id_wanted, (v, l)) == selected && v != &pref.current)
            .cloned()
            .context(STALE)?;
        self.review(choice, scope, &selected, pref, next, label)
    }

    fn options(&self, scope: &str, title: &str, field: &str, pref: &Preference) -> Page {
        let back = row(scope, &format!("Back to {title}"), "");
        if pref.target == Target::Thread(Field::Access) && self.busy {
            return Page::new(
                "Thread access",
                "Wait for the current turn to finish",
                vec![row(scope, pref.value(), "Locked while working"), back],
            );
        }
        if pref.target == Target::ManualUpdate {
            return Page::new(
                pref.title,
                "Manual updates",
                vec![
                    row(scope, "Update on the Rex host", update::PREVIEW_UPDATE),
                    back,
                ],
            );
        }
        if scope == "shared" && !self.writable {
            let help = if self.local {
                access::enable_hint()
            } else {
                "Use T3 Code on this machine"
            };
            return Page::new(
                "T3 Code · Read only",
                &self.name,
                vec![
                    row(scope, pref.title, pref.value()),
                    row(scope, "Shared settings require access", help),
                    back,
                ],
            );
        }
        let hint = if pref.confirm().is_some() {
            "Review change"
        } else {
            ""
        };
        let mut options: Vec<_> = pref
            .options
            .iter()
            .map(|(value, label)| {
                if value == &pref.current {
                    row(scope, label, "Current")
                } else {
                    row(key(field, (value, label)), label, hint)
                }
            })
            .collect();
        options.push(back);
        Page::new(pref.title, &format!("{title} · {}", pref.value()), options)
    }

    fn review(
        &self,
        choice: &str,
        scope: &str,
        selected: &str,
        pref: Preference,
        next: Value,
        label: String,
    ) -> Result<Step> {
        let mut access_warning = None;
        if pref.target == Target::Thread(Field::Model) && !self.busy {
            let mut changed = self.settings.clone();
            changed.set_model(&self.config, next.as_str().context(STALE)?);
            if changed.mode != self.settings.mode {
                access_warning = Some(format!(
                    "Access will change from {} to {}",
                    self.settings.mode_label(),
                    changed.mode_label()
                ));
            }
        }
        if let Some(note) = access_warning.as_deref().or_else(|| pref.confirm()) {
            let accept = key(selected, ("apply", note));
            if choice == selected {
                let apply = if scope == "shared" {
                    format!("Apply to {}", self.name)
                } else {
                    format!("Apply · {}", pref.title)
                };
                return Ok(Step::Show(Page::new(
                    pref.title,
                    note,
                    vec![
                        row(scope, "Cancel", note),
                        row(accept, &apply, &format!("{} → {label}", pref.value())),
                    ],
                )));
            }
            ensure!(choice == accept, STALE);
        } else {
            ensure!(choice == selected, STALE);
        }
        Ok(Step::Save(pref, next, label))
    }

    async fn step(&self, client: &Env, state: &ThreadState, choice: &str) -> Result<Page> {
        let (pref, value, label) = match self.resolve(choice)? {
            Step::Show(page) => return Ok(page),
            Step::Save(pref, value, label) => (pref, value, label),
        };
        let note = match pref.target {
            Target::Shared(key) => {
                access::save(client, key, &pref.current, &value).await?;
                format!("Saved on {}", self.name)
            }
            Target::Thread(field) => {
                let mut next = self.settings.clone();
                next.choose(
                    field,
                    &self.config,
                    value.as_str().context(STALE)?.to_owned(),
                );
                let thread = format!("{}/{}", self.machine, self.thread);
                if pick::apply(client, state, &self.config, &thread, field, &next).await? {
                    "Ready for the next message".into()
                } else {
                    "Saved for this thread".into()
                }
            }
            Target::Local(key) => {
                width::set_setting(key, (!value.is_null()).then_some(value))?;
                format!("Saved in {}", product())
            }
            Target::ManualUpdate => anyhow::bail!(STALE),
        };
        Ok(Page::new(
            &note,
            pref.title,
            vec![
                row("done", "Done", &format!("{} · {label}", pref.title)),
                row("home", "Back to Settings", ""),
            ],
        ))
    }
}

pub async fn choose(client: &Env, state: &ThreadState, selection: &panel::Selection) -> Result<()> {
    let mut choice = match selection.choice.as_deref() {
        None => "home".into(),
        Some(id) => {
            let (index, route) = id.split_once(':').context(STALE)?;
            ensure!(index.parse::<usize>().is_ok(), STALE);
            route.to_owned()
        }
    };
    let mut fresh = None;
    while choice != "done" {
        let state = fresh.as_ref().unwrap_or(state);
        let config =
            if choice == "home" || choice.starts_with("thread") || choice.starts_with("shared") {
                client.server_config().await?
            } else {
                Value::Null
            };
        let live = Settings::of_thread(&config, state.thread());
        let mut settings = live.clone();
        let key = format!("{}/{}", client.id(), state.thread_id());
        if let Some(draft) = draft::load(&key) {
            draft.over(&config, &mut settings);
            settings.mode.clone_from(&live.mode);
        }
        let menu = Menu {
            machine: client.id(),
            thread: state.thread_id(),
            name: if client.name().is_empty() {
                "This machine".into()
            } else {
                clean(client.name())
            },
            writable: access::writable(client),
            local: client.is_local(),
            busy: state.active_run().is_some(),
            config,
            settings,
            live,
        };
        let page = menu.step(client, state, &choice).await?;
        if selection.native() {
            println!("{}", page.prompt().as_deref().unwrap_or("null"));
            return Ok(());
        }
        let Some(id) = panel::choose(&page.title, &[&page.hint], page.rows, "Choose").await? else {
            break;
        };
        if id == "home" || id.starts_with("thread") {
            fresh = Some(client.thread(state.thread_id(), true).await?);
        }
        choice = id;
    }
    Ok(())
}
