//! The `sst` binary as a person runs it.

use std::process::Command;

fn sst(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_sst"))
        .args(args)
        .env_remove("ANTHROPIC_API_KEY")
        .output()
        .expect("sst runs")
}

#[test]
fn help_lists_the_map_command() {
    let output = sst(&["--help"]);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("map"));
}

#[test]
fn a_usage_mistake_exits_with_status_2() {
    let output = sst(&["map"]);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn map_without_an_api_key_stops_before_analysis() {
    let output = sst(&[
        "map",
        ".",
        "--language",
        "rust",
        "--target",
        "lib",
        "--configuration",
        "default",
        "--evaluator",
        "llm",
        "--out",
        "unused.toml",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "sst: --evaluator llm needs a Claude API key in ANTHROPIC_API_KEY\n"
    );
}

/// A fresh folder holding the example map saved as `base.toml` and `draft`
/// as `draft.toml`.
fn draft_folder(name: &str, draft: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sst-draft-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let base = map_persist::save(&map_persist::MapDocument::Map(
        project_map::example::sharsheret(),
    ));
    std::fs::write(dir.join("base.toml"), base).unwrap();
    std::fs::write(dir.join("draft.toml"), draft).unwrap();
    dir
}

const DRAFT: &str = "format = 1\nkind = \"draft\"\nbase = \"base.toml\"\n\n[modules.map-cache]\nname = \"map-cache\"\nreview = { state = \"unreviewed\" }\n";

#[test]
fn draft_check_passes_a_sound_draft_and_fails_on_problems() {
    let dir = draft_folder("check", DRAFT);
    let draft = dir.join("draft.toml");
    let output = sst(&["draft", "check", draft.to_str().unwrap()]);
    assert!(output.status.success(), "{output:?}");

    std::fs::write(&draft, DRAFT.replace("unreviewed", "unknown")).unwrap();
    let output = sst(&["draft", "check", draft.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("{}:7:", draft.display())),
        "{stderr}"
    );
    assert!(stderr.contains("the draft has 1 problem(s)"), "{stderr}");
}

#[test]
fn draft_render_writes_the_page() {
    let dir = draft_folder("render", DRAFT);
    let out = dir.join("draft.html");
    let output = sst(&[
        "draft",
        "render",
        dir.join("draft.toml").to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "{output:?}");
    assert!(std::fs::read_to_string(out).unwrap().contains("map-cache"));
}

#[test]
fn the_architecture_map_has_no_problems() {
    let draft = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/architecture/sharsheret.toml"
    );
    let output = sst(&["draft", "check", draft]);
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn show_refuses_a_saved_map_whose_parts_do_not_fit() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("show_refuses");
    std::fs::create_dir_all(&dir).expect("scratch directory created");
    let mut map = project_map::example::sharsheret();
    map.modules.clear();
    let saved = dir.join("broken.toml");
    std::fs::write(
        &saved,
        map_persist::save(&map_persist::MapDocument::Map(map)),
    )
    .expect("map written");
    let page = dir.join("broken.html");
    if page.exists() {
        std::fs::remove_file(&page).expect("old page removed");
    }
    let output = sst(&[
        "show",
        &saved.display().to_string(),
        "--page",
        &page.display().to_string(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("broken.toml is not shown"), "{stderr}");
    assert!(!page.exists());
}

#[test]
fn show_creates_missing_parent_folders_and_names_paths_on_file_errors() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("show_parent_dirs");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch directory created");
    let saved = dir.join("map.toml");
    std::fs::write(
        &saved,
        map_persist::save(&map_persist::MapDocument::Map(
            project_map::example::sharsheret(),
        )),
    )
    .expect("map written");

    // Missing nested parent folders are created for `sst show --page`.
    let nested = dir.join("missing/nested/page.html");
    let output = sst(&[
        "show",
        &saved.display().to_string(),
        "--page",
        &nested.display().to_string(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        std::fs::read_to_string(&nested)
            .expect("page written")
            .contains("sharsheret")
    );

    // When creating the parent folder fails (a file sits where a folder is
    // needed), the error names both the output path and the blocking folder.
    let blocked = saved.join("sub/page.html");
    let output = sst(&[
        "show",
        &saved.display().to_string(),
        "--page",
        &blocked.display().to_string(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(&blocked.display().to_string()), "{stderr}");
    assert!(
        stderr.contains(&saved.join("sub").display().to_string()),
        "{stderr}"
    );

    // Reading a missing map file names the missing path.
    let missing_map = dir.join("no-such-map.toml");
    let output = sst(&[
        "show",
        &missing_map.display().to_string(),
        "--page",
        &dir.join("unused.html").display().to_string(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&missing_map.display().to_string()),
        "{stderr}"
    );
}

#[test]
fn draft_render_creates_missing_parent_folders_and_names_paths_on_file_errors() {
    let dir = draft_folder("render-nested", DRAFT);
    let draft = dir.join("draft.toml");

    // Missing nested parent folders are created for `sst draft render --out`.
    let nested = dir.join("missing/nested/draft.html");
    let output = sst(&[
        "draft",
        "render",
        draft.to_str().unwrap(),
        "--out",
        nested.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        std::fs::read_to_string(&nested)
            .expect("draft page written")
            .contains("map-cache")
    );

    // When creating the parent folder fails, the error names both paths.
    let blocked = draft.join("sub/draft.html");
    let output = sst(&[
        "draft",
        "render",
        draft.to_str().unwrap(),
        "--out",
        blocked.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(&blocked.display().to_string()), "{stderr}");
    assert!(
        stderr.contains(&draft.join("sub").display().to_string()),
        "{stderr}"
    );

    // Reading a missing draft names its path.
    let missing_draft = dir.join("no-such-draft.toml");
    let output = sst(&["draft", "check", missing_draft.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&missing_draft.display().to_string()),
        "{stderr}"
    );
}

#[test]
fn eval_reads_reason_from_stdin_and_refuses_local_paths_and_expanded_path() {
    use graph_evaluator_manual::commands::instructions;
    use graph_evaluator_manual::store::{DirStore, WorkbookStore};
    use graph_evaluator_manual::workbook::{ByteOffsets, ClusterPlan, Presentation, present};
    use project_graph::{
        Build, BuildUnit, Dispatch, Endpoint, Fact, FactId, FactKind, GraphId, Hop, Item, ItemId,
        ItemKind, Module, ModuleId, ProjectGraph, Route, RouteEnd, RouteId, Support, UnitId,
        Visibility,
    };
    use std::collections::BTreeMap;
    use std::io::Write;
    use std::process::Stdio;

    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("eval_stdin_and_local_paths");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let graph = ProjectGraph {
        id: GraphId("bin-eval@1".into()),
        build: Build {
            project: "sample".into(),
            source_revision: "abc".into(),
            target: "bin".into(),
            configuration: "default".into(),
        },
        modules: BTreeMap::from([
            (
                ModuleId("app".into()),
                Module {
                    name: "app".into(),
                    root: "src/app".into(),
                },
            ),
            (
                ModuleId("disk".into()),
                Module {
                    name: "disk".into(),
                    root: "src/disk".into(),
                },
            ),
        ]),
        units: BTreeMap::from([
            (
                UnitId("app/bin".into()),
                BuildUnit {
                    module: ModuleId("app".into()),
                    target: "bin".into(),
                    settings: BTreeMap::new(),
                },
            ),
            (
                UnitId("disk/lib".into()),
                BuildUnit {
                    module: ModuleId("disk".into()),
                    target: "lib".into(),
                    settings: BTreeMap::new(),
                },
            ),
        ]),
        items: BTreeMap::from([
            (
                ItemId("app::main".into()),
                Item {
                    module: ModuleId("app".into()),
                    name: "main".into(),
                    kind: ItemKind::Function,
                    visibility: Visibility::Exported,
                    signature: None,
                    declaration: None,
                },
            ),
            (
                ItemId("disk::open".into()),
                Item {
                    module: ModuleId("disk".into()),
                    name: "open".into(),
                    kind: ItemKind::Function,
                    visibility: Visibility::Exported,
                    signature: None,
                    declaration: None,
                },
            ),
        ]),
        facts: BTreeMap::from([(
            FactId("f1".into()),
            Fact {
                unit: UnitId("app/bin".into()),
                subject: Endpoint::Item(ItemId("app::main".into())),
                kind: FactKind::Call(Dispatch::Direct),
                object: Endpoint::Item(ItemId("disk::open".into())),
                site: None,
            },
        )]),
        routes: BTreeMap::from([(
            RouteId("r1".into()),
            Route {
                use_sites: vec![],
                origin: Endpoint::Item(ItemId("disk::open".into())),
                hops: vec![Hop {
                    to: Endpoint::Item(ItemId("app::main".into())),
                    facts: vec![FactId("f1".into())],
                    support: Support::Established,
                }],
                end: RouteEnd::ReachedUse,
            },
        )]),
        gaps: Vec::new(),
    };

    let store = DirStore::new(&dir);
    let wb = present(
        &graph,
        &Presentation {
            page_size: 10,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );
    store
        .save_workbook(&wb, &instructions("sst eval", &wb))
        .unwrap();

    let wb_arg = dir.display().to_string();

    // 1. Piping `--reason-file -` preserves `$PATH` verbatim.
    let mut child = Command::new(env!("CARGO_BIN_EXE_sst"))
        .args([
            "eval",
            "--workbook",
            &wb_arg,
            "relate",
            "routes/app+disk",
            "--kind",
            "direct-use",
            "--cite",
            "route:r1",
            "--reason-file",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("sst spawns");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"Reads $PATH to locate the helper binary.\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let shown = sst(&["eval", "--workbook", &wb_arg, "show", "routes/app+disk"]);
    assert!(shown.status.success());
    let shown_out = String::from_utf8_lossy(&shown.stdout);
    assert!(
        shown_out.contains("Reads $PATH to locate the helper binary."),
        "{shown_out}"
    );

    // 2. An expanded `$PATH` list is refused (exit 1) with explanation and resubmit steps.
    let refused = sst(&[
        "eval",
        "--workbook",
        &wb_arg,
        "relate",
        "routes/app+disk",
        "--kind",
        "direct-use",
        "--cite",
        "route:r1",
        "--reason",
        "Reads /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin.",
    ]);
    assert_eq!(refused.status.code(), Some(1));
    let out = String::from_utf8_lossy(&refused.stdout);
    assert!(
        out.contains("expanded environment variable")
            && out.contains("--reason-file -")
            && out.contains("<<'EOF'"),
        "{out}"
    );

    // 3. The user's `HOME` directory from the environment is refused.
    let custom_home = "/srv/fake-user-home";
    let home_refused = Command::new(env!("CARGO_BIN_EXE_sst"))
        .env("HOME", custom_home)
        .args([
            "eval",
            "--workbook",
            &wb_arg,
            "defer",
            "app",
            "--reason",
            "Read /srv/fake-user-home/.config.",
        ])
        .output()
        .expect("sst runs");
    assert_eq!(home_refused.status.code(), Some(1));
    let out = String::from_utf8_lossy(&home_refused.stdout);
    assert!(out.contains(custom_home), "{out}");

    // 4. The workbook's own directory is refused.
    let wb_reason = format!("Copied from {wb_arg}/INSTRUCTIONS.md.");
    let wb_refused = sst(&[
        "eval",
        "--workbook",
        &wb_arg,
        "defer",
        "app",
        "--reason",
        &wb_reason,
    ]);
    assert_eq!(wb_refused.status.code(), Some(1));
    let out = String::from_utf8_lossy(&wb_refused.stdout);
    assert!(out.contains("local path"), "{out}");
}

#[test]
fn reuse_answers_preserves_assembled_map_hop_roles_with_double_digit_relationship_ids() {
    use graph_evaluator_manual::answers::{Answers, PieceAnswers, RelationshipAnswer};
    use graph_evaluator_manual::checking;
    use graph_evaluator_manual::reuse;
    use graph_evaluator_manual::workbook::{
        ByteOffsets, ClusterPlan, PieceId, Presentation, present,
    };
    use project_graph::{
        Build, BuildUnit, Endpoint, Fact, FactId, FactKind, GraphId, Hop, Item, ItemId, ItemKind,
        Module, ModuleId, ProjectGraph, Route, RouteEnd, RouteId, Support, UnitId, Visibility,
    };
    use project_map::UseRole;
    use std::collections::BTreeMap;

    let graph = ProjectGraph {
        id: GraphId("order-test@1".into()),
        build: Build {
            project: "sample".into(),
            source_revision: "abc".into(),
            target: "bin".into(),
            configuration: "default".into(),
        },
        modules: BTreeMap::from([
            (
                ModuleId("app".into()),
                Module {
                    name: "app".into(),
                    root: "crates/app".into(),
                },
            ),
            (
                ModuleId("disk".into()),
                Module {
                    name: "disk".into(),
                    root: "crates/disk".into(),
                },
            ),
        ]),
        units: BTreeMap::from([
            (
                UnitId("app/lib".into()),
                BuildUnit {
                    module: ModuleId("app".into()),
                    target: "lib".into(),
                    settings: BTreeMap::new(),
                },
            ),
            (
                UnitId("disk/lib".into()),
                BuildUnit {
                    module: ModuleId("disk".into()),
                    target: "lib".into(),
                    settings: BTreeMap::new(),
                },
            ),
        ]),
        items: BTreeMap::from([
            (
                ItemId("app::main".into()),
                Item {
                    module: ModuleId("app".into()),
                    name: "main".into(),
                    kind: ItemKind::Function,
                    visibility: Visibility::Exported,
                    signature: None,
                    declaration: None,
                },
            ),
            (
                ItemId("disk::DiskStore".into()),
                Item {
                    module: ModuleId("disk".into()),
                    name: "DiskStore".into(),
                    kind: ItemKind::Type,
                    visibility: Visibility::Exported,
                    signature: None,
                    declaration: None,
                },
            ),
        ]),
        facts: BTreeMap::from([(
            FactId("f-construct".into()),
            Fact {
                unit: UnitId("app/lib".into()),
                subject: Endpoint::Item(ItemId("app::main".into())),
                kind: FactKind::Construct,
                object: Endpoint::Item(ItemId("disk::DiskStore".into())),
                site: None,
            },
        )]),
        routes: BTreeMap::from([(
            RouteId("r-wire".into()),
            Route {
                use_sites: vec![],
                origin: Endpoint::Item(ItemId("disk::DiskStore".into())),
                hops: vec![Hop {
                    to: Endpoint::Item(ItemId("app::main".into())),
                    facts: vec![FactId("f-construct".into())],
                    support: Support::Established,
                }],
                end: RouteEnd::ReachedUse,
            },
        )]),
        gaps: Vec::new(),
    };
    let wb = present(
        &graph,
        &Presentation {
            page_size: 20,
            source: &ByteOffsets,
            command: Some("sst eval"),
            clusters: &ClusterPlan::proposed(),
        },
    );

    // 12 relationships in `routes/app+disk`: `#10` (wires) precedes `#7`
    // (full-injection) in `BTreeMap` order and both cite `fact:f-construct`.
    let mut old_answers = Answers::new();
    let mut rels = BTreeMap::new();
    for n in 1..=12 {
        let (kind, cite) = match n {
            10 => (
                "wires",
                vec!["route:r-wire".into(), "fact:f-construct".into()],
            ),
            7 => (
                "full-injection",
                vec!["route:r-wire".into(), "fact:f-construct".into()],
            ),
            _ => ("direct-use", vec!["route:r-wire".into()]),
        };
        rels.insert(
            format!("routes/app+disk#{n}"),
            RelationshipAnswer {
                kind: kind.into(),
                reason: format!("Relationship {n}."),
                cite,
            },
        );
    }
    old_answers.insert(
        PieceId("routes/app+disk".into()),
        PieceAnswers {
            relationships: rels,
            ..Default::default()
        },
    );

    let orig_eval = checking::assemble(&wb, &old_answers).unwrap().evaluation;
    let orig_map = map_builder::build_map(&graph, &orig_eval).unwrap().map;

    let carried = reuse::carry_over(&wb, &wb, &old_answers, &[]);
    assert!(carried.dropped.is_empty(), "{:?}", carried.dropped);
    let reused_eval = checking::assemble(&wb, &carried.answers)
        .unwrap()
        .evaluation;
    let reused_map = map_builder::build_map(&graph, &reused_eval).unwrap().map;

    // The assembled map is identical, and the hop keeps `UseRole::Wires`.
    assert_eq!(reused_map, orig_map);
    let route = &reused_map.routes[&project_map::RouteId("r-wire".into())];
    assert_eq!(route.hops[0].role, Some(UseRole::Wires));
}

#[test]
fn draft_check_and_render_support_format_4_module_repository() {
    let draft_text = "format = 4\nkind = \"draft\"\nbase = \"base.toml\"\n\n[modules.kkt-pro-auth]\nname = \"kkt-pro-auth\"\nrepository = \"kkt-pro\"\nreview = { state = \"unreviewed\" }\n";
    let dir = draft_folder("repo", draft_text);
    let draft = dir.join("draft.toml");
    let out = dir.join("draft.html");

    let checked = sst(&["draft", "check", draft.to_str().unwrap()]);
    assert!(checked.status.success(), "{checked:?}");
    let stderr = String::from_utf8_lossy(&checked.stderr);
    assert!(stderr.contains("no problems"), "{stderr}");
    assert!(
        stderr.contains("repository kkt-pro (1 module): kkt-pro-auth"),
        "{stderr}"
    );
    assert!(stderr.contains("repository sharsheret ("), "{stderr}");

    let rendered = sst(&[
        "draft",
        "render",
        draft.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(rendered.status.success(), "{rendered:?}");
    let page = std::fs::read_to_string(&out).unwrap();
    assert!(page.contains(r#""repositories":["sharsheret","kkt-pro"]"#));
    assert!(page.contains(r#""repository":"kkt-pro""#));
    assert!(page.contains(r#"id="repos-menu""#));
}
