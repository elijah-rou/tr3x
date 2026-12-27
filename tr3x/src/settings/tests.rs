use super::*;
use serde_json::json;

fn example() -> Menu<'static> {
    let mut menu = Menu {
        live: Settings::default(),
        machine: "lab",
        thread: "forecast",
        name: "Studio".into(),
        busy: false,
        settings: Settings {
            instance: "alpha".into(),
            model: "fast".into(),
            effort: Some("high".into()),
            mode: "approval-required".into(),
        },
        config: json!({
            "settings":{
                "providerInstances":{"private":"hidden-value"},
                "enableAgentDeviceAccess":true,
                "promptSuggestionsEnabled":true,
                "defaultModelSelection":{"instanceId":"alpha","model":"fast","options":[{"id":"effort","value":"high"}]},
                "sidebarAutoSettleAfterDays":7,
                "responseStreamingMode":"paragraph",
                "enableProviderUpdateChecks":true,
            },
            "providers":[
                {"displayName":"First", "instanceId":"alpha","models":[
                    {"slug":"fast","name":"Fast","capabilities":{"optionDescriptors":[
                        {"id":"effort","type":"select","options":[{"id":"high","label":"High"},{"id":"low","label":"Low"}]}
                    ]}},
                    {"slug":"slow","name":"Slow"}
                ]},
                {"displayName":"Other","instanceId":"beta","supportedRuntimeModes":["full-access"],"models":[{"slug":"slow","name":"Slow"}]},
                {"enabled":false,"instanceId":"gone","models":[{"slug":"hidden-value"}]}
            ]
        }),
    };
    menu.live = menu.settings.clone();
    menu
}

fn page(menu: &Menu, choice: &str) -> Page {
    let Step::Show(page) = menu.resolve(choice).unwrap() else {
        panic!("Unexpected write")
    };
    page
}

fn select(menu: &Menu, labels: &[&str]) -> String {
    let mut choice = "home".to_owned();
    for label in labels {
        choice = page(menu, &choice)
            .rows
            .into_iter()
            .find(|row| row.label == *label)
            .unwrap_or_else(|| panic!("Missing {label}"))
            .id;
    }
    choice
}

#[test]
fn shared_preferences_are_neither_listed_nor_addressable() {
    let menu = example();
    let home = menu.home();
    assert_eq!(
        home.rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["thread", "local", "connections"]
    );
    assert!(!home.prompt().unwrap().contains("hidden-value"));
    assert!(menu.resolve("shared").is_err());
}

#[test]
fn a_single_provider_needs_only_model_names_and_one_current_marker() {
    let mut menu = example();
    menu.config["providers"].as_array_mut().unwrap().truncate(1);
    let models = page(&menu, &select(&menu, &["Thread", "Model"]));
    let labels: Vec<_> = models
        .rows
        .iter()
        .map(|row| (row.label.as_str(), row.trailing.text()))
        .collect();
    assert_eq!(
        labels,
        [("Fast", "Current"), ("Slow", ""), ("Back to Thread", "")]
    );
}

#[test]
fn qualified_models_keep_the_provider_and_warn_before_changing_access() {
    let menu = example();
    let review = page(&menu, &select(&menu, &["Thread", "Model", "Slow · Other"]));
    assert!(review.hint.starts_with("Access will change"));
    assert_eq!(review.rows[0].label, "Cancel");
    assert!(matches!(
        menu.resolve(&review.rows[1].id),
        Ok(Step::Save(_, _, _))
    ));
}

#[test]
fn an_effort_choice_belongs_to_its_current_model_and_run_state() {
    let mut menu = example();
    let choice = select(&menu, &["Thread", "Effort", "Low"]);
    let Step::Save(pref, _, _) = menu.resolve(&choice).unwrap() else {
        panic!("Missing change")
    };
    assert!(matches!(pref.target, Target::Thread(Field::Effort)));
    menu.busy = true;
    assert!(menu.resolve(&choice).is_err());
    menu.busy = false;
    menu.settings.model = "slow".into();
    assert!(menu.resolve(&choice).is_err());
    assert!(
        !page(&menu, "thread")
            .rows
            .iter()
            .any(|r| r.label == "Effort")
    );
}

#[test]
fn busy_access_uses_the_running_provider_and_effort_excludes_prompt_only_values() {
    let mut menu = example();
    let effort =
        &mut menu.config["providers"][0]["models"][0]["capabilities"]["optionDescriptors"][0];
    effort["promptInjectedValues"] = json!(["low"]);
    let values = page(&menu, &select(&menu, &["Thread", "Effort"]));
    assert!(!values.rows.iter().any(|r| r.label == "Low"));
    menu.busy = true;
    menu.settings.set_model(&menu.config, "beta/slow");
    let access = page(&menu, &select(&menu, &["Thread", "Access"]));
    assert!(access.rows.iter().all(|r| r.id == "thread"));
    assert_eq!(access.rows[0].label, "Supervised");
    assert!(access.rows[0].detail.contains("Locked"));
}

#[test]
fn arbitrary_paths_and_unavailable_values_cannot_be_saved() {
    let menu = example();
    for id in [
        "home/unexpected",
        "other",
        "shared/",
        "thread/anything/else",
        "local/updates/auto",
        "shared/deviceAccess/on/apply",
    ] {
        assert!(menu.resolve(id).is_err());
    }
}

#[test]
fn new_threads_use_only_available_model_options_and_preserve_provider_ids() {
    let mut config = example().config;
    let descriptor =
        &mut config["providers"][0]["models"][0]["capabilities"]["optionDescriptors"][0];
    descriptor["role"] = json!("reasoning");
    descriptor["id"] = json!("thinking_budget");
    descriptor["options"][0]["isDefault"] = json!(true);
    let mut local = json!({"defaultModel":"alpha/fast","reasoningByModel":{"alpha/fast":"low","beta/fast":"high"}});
    let saved = local.as_object_mut().unwrap();
    let selected = new_thread_selection(&config, saved).unwrap();
    let (plan, _) = t3client::models::plan_new_thread(&config, "p", &selected.choice()).unwrap();
    assert_eq!(
        plan.model_selection.unwrap()["options"],
        json!([{"id":"thinking_budget","value":"low"}])
    );
    for stale in ["removed", "low"] {
        if stale == "low" {
            config["providers"][0]["models"][0]["capabilities"]["optionDescriptors"][0]["promptInjectedValues"] =
                json!(["low"]);
        }
        saved["reasoningByModel"]["alpha/fast"] = json!(stale);
        assert_eq!(
            preferences::new_threads(&config, saved)[1].value(),
            "Model default"
        );
        assert_eq!(
            new_thread_selection(&config, saved)
                .unwrap()
                .effort
                .as_deref(),
            Some("high")
        );
    }
    saved["defaultModel"] = json!("alpha/slow");
    assert_eq!(preferences::new_threads(&config, saved).len(), 1);
    assert_eq!(new_thread_selection(&config, saved).unwrap().effort, None);
    for id in ["gone/hidden-value", "missing/fast"] {
        saved["defaultModel"] = json!(id);
        assert!(new_thread_selection(&config, saved).is_none());
        assert_eq!(preferences::new_threads(&config, saved).len(), 1);
    }
    saved.remove("defaultModel");
    assert!(new_thread_selection(&config, saved).is_none());
    assert_eq!(
        preferences::new_threads(&config, saved)[0].value(),
        "Follow T3 Code"
    );
}
