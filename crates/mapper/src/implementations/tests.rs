use super::*;

#[test]
fn a_plain_workbook_path_is_used_as_is() {
    assert_eq!(
        eval_command(Path::new("/tmp/sst-sample/work_book.1")),
        "sst eval --workbook /tmp/sst-sample/work_book.1"
    );
}

#[test]
fn other_paths_are_quoted_for_the_shell() {
    assert_eq!(
        eval_command(Path::new("/tmp/my work")),
        "sst eval --workbook '/tmp/my work'"
    );
    assert_eq!(
        eval_command(Path::new("/tmp/it's $HOME")),
        r"sst eval --workbook '/tmp/it'\''s $HOME'"
    );
}

fn selection() -> BuildSelection {
    BuildSelection {
        root: "/src/project".into(),
        target: "lib".into(),
        configuration: "default features".into(),
    }
}

#[test]
fn the_llm_evaluator_needs_an_api_key() {
    let installed = Installed {
        anthropic_api_key: None,
        local_paths: vec![],
    };
    let Err(error) = installed.evaluator(&EvaluatorChoice::Llm, &selection(), &LayerPlan::Proposed)
    else {
        panic!("no evaluator without a key")
    };
    assert!(error.0.contains("ANTHROPIC_API_KEY"));
}

#[test]
fn with_a_key_the_llm_evaluator_is_supplied_without_contacting_the_api() {
    let installed = Installed {
        anthropic_api_key: Some("test-key".into()),
        local_paths: vec![],
    };
    assert!(
        installed
            .evaluator(&EvaluatorChoice::Llm, &selection(), &LayerPlan::Proposed)
            .is_ok()
    );
}

#[test]
fn an_invalid_fixed_layer_list_is_refused_before_any_evaluator_is_built() {
    let installed = Installed {
        anthropic_api_key: Some("test-key".into()),
        local_paths: vec![],
    };
    for layers in [vec![], vec!["top".to_string(), " ".to_string()]] {
        let plan = LayerPlan::Fixed {
            layers,
            previous: BTreeMap::new(),
        };
        let Err(error) = installed.evaluator(&EvaluatorChoice::Llm, &selection(), &plan) else {
            panic!("an invalid list is refused")
        };
        assert!(
            error.0.starts_with("the layers cannot be fixed"),
            "{}",
            error.0
        );
    }
}

#[test]
fn reuse_answers_rejects_overlapping_directories_and_missing_workbook() {
    let installed = Installed {
        anthropic_api_key: None,
        local_paths: vec![],
    };
    let root = std::env::temp_dir().join(format!("sst-impl-reuse-overlap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let old_wb = root.join("old-wb");
    std::fs::create_dir_all(&old_wb).unwrap();

    let mut overlapping = vec![
        old_wb.clone(),
        old_wb.join("answers"),
        old_wb.join("nested/new"),
        root.clone(),
    ];
    #[cfg(unix)]
    {
        let link = root.join("old-link");
        std::os::unix::fs::symlink(&old_wb, &link).unwrap();
        overlapping.push(link.join("answers"));
    }

    for workbook in overlapping {
        let choice = EvaluatorChoice::Manual {
            workbook: workbook.clone(),
            agent: Agent::None,
            reuse_answers: Some(old_wb.clone()),
        };
        let Err(error) = installed.evaluator(&choice, &selection(), &LayerPlan::Proposed) else {
            panic!(
                "overlapping destination {} must be refused",
                workbook.display()
            )
        };
        assert!(
            error.0.contains("must not overlap"),
            "workbook {}: {}",
            workbook.display(),
            error.0
        );
    }

    // Sibling with a shared prefix is NOT overlapping (fails only because
    // `old-wb` has no `workbook.json` yet).
    let sibling = EvaluatorChoice::Manual {
        workbook: root.join("old-wb-2"),
        agent: Agent::None,
        reuse_answers: Some(old_wb.clone()),
    };
    let Err(error) = installed.evaluator(&sibling, &selection(), &LayerPlan::Proposed) else {
        panic!("missing old workbook.json must be refused")
    };
    assert!(
        error
            .0
            .contains("there is no workbook to reuse answers from"),
        "{}",
        error.0
    );
    let _ = std::fs::remove_dir_all(&root);
}
