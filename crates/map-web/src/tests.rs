use super::*;
use project_map::example::sharsheret;

/// The map data embedded in a page, parsed back from the page text.
fn embedded(page: &str) -> serde_json::Value {
    let start = page.find(r#"id="map-data">"#).expect("data element") + r#"id="map-data">"#.len();
    let end = start
        + page[start..]
            .find("</script>")
            .expect("data element closes");
    serde_json::from_str(&page[start..end]).expect("embedded data is JSON")
}

#[test]
fn the_page_embeds_the_map_and_the_viewer_once() {
    let page = page(&sharsheret());
    assert_eq!(embedded(&page)["meta"]["project"], "sharsheret");
    assert_eq!(page.matches(SCRIPT).count(), 1);
    assert!(!page.contains(DATA_SLOT) && !page.contains(SCRIPT_SLOT));
}

#[test]
fn markup_in_map_text_cannot_close_the_data_element() {
    let mut map = sharsheret();
    map.project = "</script><script>alert(1)</script> & co".into();
    let page = page(&map);
    assert!(!page.contains("<script>alert(1)"));
    assert_eq!(embedded(&page)["meta"]["project"], map.project.as_str());
}

#[test]
fn slot_names_in_map_text_are_kept_as_data() {
    let mut map = sharsheret();
    map.project = format!("{SCRIPT_SLOT} {DATA_SLOT}");
    let page = page(&map);
    assert_eq!(page.matches(SCRIPT).count(), 1);
    assert_eq!(embedded(&page)["meta"]["project"], map.project.as_str());
}

#[test]
fn the_viewer_script_cannot_end_its_own_element() {
    assert!(!SCRIPT.to_ascii_lowercase().contains("</script"));
}

#[test]
fn a_map_without_a_source_embeds_none() {
    let mut map = sharsheret();
    map.source = None;
    assert!(embedded(&page(&map))["meta"]["source"].is_null());
}

#[test]
fn page_data_counts_set_aside_routes_separately_and_keeps_reasons() {
    let mut map = sharsheret();
    for route in map.routes.values_mut() {
        route.status = project_map::Status::Observed;
    }
    let id = map.routes.keys().next().unwrap().clone();
    map.routes.get_mut(&id).unwrap().description = project_map::Review::Deferred {
        reason: "Routine call.".into(),
    };
    let unreviewed = map.routes.keys().nth(1).unwrap().clone();
    map.routes.get_mut(&unreviewed).unwrap().description = project_map::Review::Unreviewed;
    let data = embedded(&page(&map));
    for show in ["current", "planned", "changes"] {
        assert_eq!(data["route_counts"][show]["set_aside"], 1);
        assert_eq!(data["route_counts"][show]["unreviewed"], 1);
        assert_eq!(data["route_counts"][show]["judged"], map.routes.len() - 2);
    }
    let route = data["routes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id.0)
        .unwrap();
    let review = &data["route_reviews"][route["review"].as_u64().unwrap() as usize];
    assert_eq!(review["status"], "set_aside");
    assert_eq!(review["reason"], "Routine call.");
}

#[test]
fn viewer_subtitle_uses_program_flag_rather_than_composition_kind() {
    let start = SCRIPT
        .find("function subtitle(c)")
        .expect("subtitle function");
    let end = start + SCRIPT[start..].find("\n  }").expect("subtitle closes") + "\n  }".len();
    let subtitle_fn = &SCRIPT[start..end];
    let script = format!(
        r#"
const STATUS_TAGS = {{ addition: "new", update: "update", removal: "remove" }};
const markOf = (status) => (status !== "observed" ? status : null);
{subtitle_fn}
console.log(JSON.stringify([
  subtitle({{ program: true, kind: "composition", status: "observed" }}),
  subtitle({{ program: false, kind: "composition", status: "observed" }}),
  subtitle({{ program: true, kind: "effect", status: "observed" }}),
  subtitle({{ program: false, kind: "composition", status: "update" }}),
  subtitle({{ program: true, kind: "composition", status: "update" }}),
]));
"#
    );
    let output = std::process::Command::new("node")
        .arg("-e")
        .arg(script)
        .output()
        .expect("node runs");
    assert!(
        output.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let got: Vec<String> = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(
        got,
        [
            "program · composition",
            "composition",
            "program · effect",
            "composition · update",
            "program · composition · update",
        ]
    );
}

#[test]
fn a_page_with_warnings_lists_them_and_a_plain_page_has_none() {
    let map = sharsheret();
    assert_eq!(embedded(&page(&map))["warnings"], serde_json::json!([]));
    let warnings = vec!["module a in layer Low uses module b in layer High".to_string()];
    let page = page_with_warnings(&map, &warnings);
    assert_eq!(embedded(&page)["warnings"], serde_json::json!(warnings));
    assert!(page.contains(r#"id="warnings""#));
}

#[test]
fn viewer_embeds_and_formats_module_repositories_and_includes_repo_filter() {
    let mut map = sharsheret();
    let first = map.modules.keys().next().unwrap().clone();
    map.modules.get_mut(&first).unwrap().repository = Some("kkt-pro".into());
    let rendered = page(&map);
    let data = embedded(&rendered);
    assert_eq!(
        data["repositories"],
        serde_json::json!(["sharsheret", "kkt-pro"])
    );
    let first_crate = data["crates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == first.0)
        .unwrap();
    assert_eq!(first_crate["repository"], "kkt-pro");
    assert!(rendered.contains(r#"id="repos-menu""#));
    assert!(rendered.contains("repo-badge"));

    let start = SCRIPT
        .find("function subtitle(c)")
        .expect("subtitle function");
    let end = start + SCRIPT[start..].find("\n  }").expect("subtitle closes") + "\n  }".len();
    let subtitle_fn = &SCRIPT[start..end];
    let script = format!(
        r#"
const STATUS_TAGS = {{ addition: "new", update: "update", removal: "remove" }};
const markOf = (status) => (status !== "observed" ? status : null);
{subtitle_fn}
console.log(JSON.stringify([
  subtitle({{ repository: "kkt-pro", program: false, kind: "logic", status: "addition" }}),
  subtitle({{ repository: "kkt-pro", program: true, kind: "composition", status: "observed" }}),
  subtitle({{ repository: null, program: false, kind: "logic", status: "addition" }}),
]));
"#
    );
    let output = std::process::Command::new("node")
        .arg("-e")
        .arg(script)
        .output()
        .expect("node runs");
    assert!(
        output.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let got: Vec<String> = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(
        got,
        [
            "kkt-pro · logic · new",
            "kkt-pro · program · composition",
            "logic · new",
        ]
    );
}
