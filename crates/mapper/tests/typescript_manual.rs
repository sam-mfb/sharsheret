//! `sst map` on the TypeScript grapher's sample workspace with the manual
//! evaluator, as a person runs it: the first run writes the workbook, `sst
//! eval` records answers and submits them, and the second run saves the map
//! and its page. Needs Node and `npm ci` in the TypeScript collector, like
//! that crate's own tests.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn sst<S: AsRef<std::ffi::OsStr>>(args: &[S]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sst"))
        .args(args)
        .output()
        .expect("sst runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn sample() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../project-graph-typescript/sample")
        .display()
        .to_string()
}

/// An empty directory of its own for each test, as tests run in parallel.
fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("typescript_manual")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("old scratch directory removed");
    }
    std::fs::create_dir_all(&dir).expect("scratch directory created");
    dir
}

/// Records a few answers in the workbook and submits them, as a person would.
fn answer(workbook: &str) {
    let eval = |args: &[&str]| {
        let output = sst(&[&["eval", "--workbook", workbook], args].concat());
        assert!(output.status.success(), "{}", text(&output.stdout));
        text(&output.stdout)
    };
    assert!(eval(&["index"]).contains("module/@sample/installer"));
    eval(&["clusters", "Program", "Core"]);
    eval(&[
        "judge",
        "module:@sample/installer",
        "--concern",
        "Installs tools, saving backups through the Backups contract",
        "--kind",
        "logic",
        "--cluster",
        "Core",
        "--reason",
        "It calls Backups.write on whatever it is given",
        "--cite",
        "route:value:call@packages/installer/src/index.ts:227:0",
    ]);
    eval(&[
        "relate",
        "routes/@sample/backup-api+@sample/installer",
        "--kind",
        "direct-use",
        "--reason",
        "installer calls the contract",
        "--cite",
        "route:use:call@packages/installer/src/index.ts:227",
    ]);
    eval(&[
        "skip-route",
        "route:value:call@packages/installer/src/index.ts:227:0",
        "--reason",
        "Routine contract call.",
    ]);
    eval(&[
        "skip-rest",
        "routes/@sample/backup-api+@sample/installer",
        "--reason",
        "Only the declared dependency remains.",
    ]);
    eval(&["submit"]);
}

fn map_args(workbook: &str, out: &Path, extra: &[&str]) -> Vec<String> {
    let sample = sample();
    let base = [
        "map",
        sample.as_str(),
        "--language",
        "typescript",
        "--target",
        "tsconfig.json",
        "--configuration",
        "tsconfig",
        "--evaluator",
        "manual",
        "--workbook",
        workbook,
        "--out",
        &out.display().to_string(),
    ];
    base.iter()
        .chain(extra)
        .map(|arg| arg.to_string())
        .collect()
}

#[test]
fn with_agent_wait_one_run_waits_for_the_answers() {
    let dir = scratch("wait");
    let workbook = dir.join("workbook").display().to_string();
    let out = dir.join("map.toml");
    let child = Command::new(env!("CARGO_BIN_EXE_sst"))
        .args(map_args(&workbook, &out, &["--agent", "wait"]))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("sst starts");
    // The workbook exists once the request is shown.
    let index = Path::new(&workbook).join("workbook.json");
    for _ in 0..600 {
        if index.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    answer(&workbook);
    let output = child.wait_with_output().expect("sst finishes");
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(text(&output.stderr).contains("Waiting for the answers to be submitted"));
    assert!(out.exists());
}

#[test]
fn a_typescript_project_is_mapped_after_its_workbook_is_answered() {
    let dir = scratch("two-runs");
    let workbook = dir.join("workbook").display().to_string();
    let out = dir.join("nested/maps/map.toml");
    let page = dir.join("nested/pages/map.html");
    let map_args = map_args(&workbook, &out, &["--page", &page.display().to_string()]);

    let first = sst(&map_args);
    assert_eq!(first.status.code(), Some(1), "{}", text(&first.stderr));
    assert!(text(&first.stderr).contains("were not submitted"));
    assert!(!out.exists());

    answer(&workbook);

    let second = sst(&map_args);
    assert!(second.status.success(), "{}", text(&second.stderr));
    let saved = std::fs::read_to_string(&out).expect("the map is saved");
    let map_persist::MapDocument::Map(map) = map_persist::load(&saved).expect("the map loads")
    else {
        panic!("a map, not a draft")
    };
    assert_eq!(map.problems(), vec![]);
    assert_eq!(map.project, "backup-sample");
    assert_eq!(
        map.routes
            [&project_map::RouteId("value:call@packages/installer/src/index.ts:227:0".into())]
            .description,
        project_map::Review::Deferred {
            reason: "Routine contract call.".into()
        }
    );
    assert!(map.routes.values().any(|route| matches!(
        &route.description, project_map::Review::Deferred { reason }
            if reason == "Only the declared dependency remains."
    )));
    assert!(matches!(
        map.routes[&project_map::RouteId("use:call@packages/installer/src/index.ts:227".into())]
            .description,
        project_map::Review::Judged { .. }
    ));
    let installer = &map.modules[&project_map::ModuleId("@sample/installer".into())];
    let project_map::Review::Judged { judgment, .. } = &installer.description else {
        panic!("the installer is judged")
    };
    assert_eq!(judgment.layer.as_ref().map(|l| l.0.as_str()), Some("Core"));
    let written = std::fs::read_to_string(&page).expect("the page is written");
    assert!(written.contains("backup-sample"));

    // The saved map reopens without analysis and shows the same page.
    let reopened = dir.join("reopened.html");
    let shown = sst(&[
        "show".to_string(),
        out.display().to_string(),
        "--page".into(),
        reopened.display().to_string(),
    ]);
    assert!(shown.status.success(), "{}", text(&shown.stderr));
    assert_eq!(
        std::fs::read_to_string(&reopened).expect("the page is written again"),
        written
    );
}

#[test]
fn an_answer_the_checks_refuse_exits_with_status_1() {
    let dir = scratch("refused");
    let workbook = dir.join("workbook").display().to_string();
    sst(&map_args(&workbook, &dir.join("map.toml"), &[]));
    let refused = sst(&[
        "eval",
        "--workbook",
        &workbook,
        "judge",
        "module:@sample/installer",
        "--concern",
        "c",
        "--kind",
        "logic",
        "--cluster",
        "Unlisted",
        "--reason",
        "r",
        "--cite",
        "route:no-such-route",
    ]);
    assert_eq!(refused.status.code(), Some(1), "{}", text(&refused.stdout));
    // A reader that goes away, as `| head` does, ends the command quietly.
    let mut piped = Command::new(env!("CARGO_BIN_EXE_sst"))
        .args(["eval", "--workbook", &workbook, "index"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("sst starts");
    drop(piped.stdout.take());
    let closed = piped.wait_with_output().expect("sst finishes");
    assert!(closed.status.success(), "{}", text(&closed.stderr));
    assert_eq!(text(&closed.stderr), "");

    let missing = sst(&[
        "eval",
        "--workbook",
        &dir.join("none").display().to_string(),
        "index",
    ]);
    assert_eq!(missing.status.code(), Some(2));
    assert!(text(&missing.stderr).contains("there is no workbook"));
}

fn snapshot_dir(root: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path.strip_prefix(base).unwrap().to_path_buf();
                out.insert(rel, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn reuse_answers_rebuilds_with_no_agent_and_drops_answers_that_fail_checks() {
    let dir = scratch("reuse-answers");
    let wb1 = dir.join("wb1");
    let wb1_str = wb1.display().to_string();
    let out1 = dir.join("map1.toml");

    // 1. Build and answer the initial workbook.
    let first = sst(&map_args(&wb1_str, &out1, &[]));
    assert_eq!(first.status.code(), Some(1), "{}", text(&first.stderr));
    answer(&wb1_str);
    let built1 = sst(&map_args(&wb1_str, &out1, &[]));
    assert!(built1.status.success(), "{}", text(&built1.stderr));
    let wb1_snapshot = snapshot_dir(&wb1);

    // `sst eval help` documents `--reuse-answers`.
    let help = sst(&["eval", "--workbook", &wb1_str, "help"]);
    assert!(help.status.success());
    assert!(
        text(&help.stdout).contains("--reuse-answers"),
        "{}",
        text(&help.stdout)
    );

    // 2. Reuse answers into a fresh workbook (`wb2`): completes in one shot
    // with `--agent none` (no agent run) and leaves `wb1` untouched.
    let wb2 = dir.join("wb2");
    let wb2_str = wb2.display().to_string();
    let out2 = dir.join("map2.toml");
    let reused = sst(&map_args(
        &wb2_str,
        &out2,
        &["--reuse-answers", &wb1_str, "--agent", "none"],
    ));
    assert!(reused.status.success(), "stderr: {}", text(&reused.stderr));
    let stderr = text(&reused.stderr);
    assert!(
        stderr.contains("copied, 0 dropped")
            && stderr.contains("All answers reused; no agent run needed."),
        "{stderr}"
    );
    assert!(out2.exists());
    assert_eq!(snapshot_dir(&wb1), wb1_snapshot);

    // 3. Copy `wb1` into `wb_polluted` and inject a local-path violation into
    // one answer: `--reuse-answers` drops that answer with the reason, keeps
    // the rest, does not auto-submit, and leaves `wb_polluted` untouched.
    let wb_polluted = dir.join("wb_polluted");
    for (rel, bytes) in &wb1_snapshot {
        let dest = wb_polluted.join(rel);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(dest, bytes).unwrap();
    }
    let answers_dir = wb_polluted.join("answers");
    let mut polluted_any = false;
    for entry in std::fs::read_dir(&answers_dir).unwrap() {
        let path = entry.unwrap().path();
        let content = std::fs::read_to_string(&path).unwrap();
        if content.contains("installer calls the contract") {
            std::fs::write(
                &path,
                content.replace(
                    "installer calls the contract",
                    "reads /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
                ),
            )
            .unwrap();
            polluted_any = true;
            break;
        }
    }
    assert!(polluted_any, "found relationship answer to pollute");
    let polluted_snapshot = snapshot_dir(&wb_polluted);

    let wb3 = dir.join("wb3");
    let wb3_str = wb3.display().to_string();
    let out3 = dir.join("map3.toml");
    let wb_polluted_str = wb_polluted.display().to_string();
    let partial = sst(&map_args(
        &wb3_str,
        &out3,
        &["--reuse-answers", &wb_polluted_str, "--agent", "none"],
    ));
    assert_eq!(partial.status.code(), Some(1), "{}", text(&partial.stderr));
    let stderr = text(&partial.stderr);
    assert!(
        stderr.contains("1 dropped")
            && stderr.contains("expanded environment variable")
            && stderr.contains("were not submitted"),
        "{stderr}"
    );
    assert!(!out3.exists());
    assert_eq!(snapshot_dir(&wb_polluted), polluted_snapshot);
}
