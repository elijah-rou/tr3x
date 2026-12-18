use super::*;
use serde_json::json;

fn example() -> Menu<'static> {
    let mut menu = Menu {
        live: Settings::default(),
        machine: "lab",
        thread: "forecast",
        name: "Studio".into(),
        local: true,
        writable: true,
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
fn unsupported_fields_and_credentials_stay_out_of_the_menu() {
    let mut menu = example();
    menu.config["settings"]["promptSuggestionsEnabled"] = json!("true");
    menu.config["settings"]["sidebarAutoSettleAfterDays"] = json!(0);
    menu.config["settings"]["responseStreamingMode"] = json!("unknown");
    let view = page(&menu, "shared");
    assert_eq!(
        view.rows
            .iter()
            .map(|r| r.label.as_str())
            .collect::<Vec<_>>(),
        [
            "Default model",
            "Check for provider updates",
            "Back to Settings"
        ]
    );
    for page in [
        view,
        page(&menu, &select(&menu, &["T3 Code", "Default model"])),
    ] {
        let prompt = page.prompt().unwrap();
        for hidden in [
            "hidden-value",
            "enableAgentDeviceAccess",
            "providerInstances",
            "options",
        ] {
            assert!(!prompt.contains(hidden));
        }
    }
}

#[test]
fn shared_changes_are_single_field_and_require_the_exact_confirmation() {
    let mut menu = example();
    let choice = select(&menu, &["T3 Code", "Prompt suggestions", "Off"]);
    let review = page(&menu, &choice);
    assert_eq!(review.rows[0].label, "Cancel");
    assert_eq!(review.rows[0].id, "shared");
    assert_eq!(review.rows[1].detail, "On → Off");
    assert!(menu.resolve(&format!("{choice}/apply")).is_err());
    let apply = &review.rows[1].id;
    let Step::Save(pref, value, _) = menu.resolve(apply).unwrap() else {
        panic!("Missing write")
    };
    assert!(matches!(
        pref.target,
        Target::Shared("promptSuggestionsEnabled")
    ));
    assert_eq!(value, json!(false));
    assert!(menu.resolve(&format!("{apply}/extra")).is_err());
    menu.machine = "somewhere-else";
    assert!(menu.resolve(apply).is_err());
    menu.machine = "lab";
    menu.thread = "different";
    assert!(menu.resolve(apply).is_err());
    menu.thread = "forecast";
    menu.writable = false;
    assert!(menu.resolve(apply).is_err());
    menu.writable = true;
    menu.config["settings"]["promptSuggestionsEnabled"] = json!(false);
    assert!(menu.resolve(apply).is_err());
}

#[test]
fn read_only_and_current_choices_are_navigation_only_and_have_distinct_native_ids() {
    let mut menu = example();
    menu.writable = false;
    let access = page(&menu, &select(&menu, &["T3 Code", "Prompt suggestions"]));
    assert!(access.title.contains("Read only"));
    assert!(access.rows.iter().all(|r| r.id == "shared"));
    let prompt: Value = serde_json::from_str(&access.prompt().unwrap()).unwrap();
    let ids: std::collections::HashSet<_> = prompt["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), access.rows.len());
    menu.writable = true;
    assert_eq!(
        select(&menu, &["T3 Code", "Default model", "Fast · First"]),
        "shared"
    );
    assert_eq!(select(&menu, &["Thread", "Effort", "High"]), "thread");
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
    let choice = select(
        &menu,
        &[
            "T3 Code",
            "Default model",
            "Slow · Other",
            "Apply to Studio",
        ],
    );
    let Step::Save(_, value, _) = menu.resolve(&choice).unwrap() else {
        panic!("Missing model")
    };
    assert_eq!(value, json!({"instanceId":"beta","model":"slow"}));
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
    let days = page(&menu, &select(&menu, &["T3 Code", "Auto-settle after"]));
    assert_eq!(days.rows[0].label, "1 day");
    assert_eq!(days.rows[89].label, "90 days");
    assert_eq!(days.rows[90].label, "Back to T3 Code · Studio");
}
