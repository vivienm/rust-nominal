//! Run on an insensitive filesystem, or set NOMINAL_CASE_INSENSITIVE_DIR to one.

use std::fs;

use nominal::{PlanError, Renamer};

fn plan_error(error: nominal::PreparationError) -> PlanError {
    match error.rejections.into_iter().next().unwrap().reason {
        nominal::RejectionReason::Plan(error) => error,
        other => panic!("expected a planning diagnostic, got {other:?}"),
    }
}

fn case_insensitive_dir() -> Option<tempfile::TempDir> {
    let configured = std::env::var_os("NOMINAL_CASE_INSENSITIVE_DIR");
    let dir = match &configured {
        Some(root) => tempfile::tempdir_in(root).unwrap(),
        None => tempfile::tempdir().unwrap(),
    };
    fs::write(dir.path().join("probe"), "probe").unwrap();
    let insensitive = dir.path().join("PROBE").exists();
    if configured.is_some() {
        assert!(insensitive, "NOMINAL_CASE_INSENSITIVE_DIR must ignore case");
    }
    fs::remove_file(dir.path().join("probe")).unwrap();
    insensitive.then_some(dir)
}

#[test]
fn case_alias_chains_vacate_targets_first() {
    for check in [false, true] {
        let Some(dir) = case_insensitive_dir() else {
            return;
        };
        let p = |name: &str| dir.path().join(name);
        fs::write(p("a"), "A").unwrap();
        fs::write(p("b"), "B").unwrap();
        let mut plan = Renamer::from_iter([(p("a"), p("b")), (p("B"), p("c"))])
            .prepare()
            .into_plan()
            .unwrap();
        if check {
            assert!(plan.reject_conflicts().is_empty());
        }
        let results: Vec<_> = plan.apply_iter().map(Result::unwrap).collect();
        assert_eq!(results[0].source, p("B"));
        assert!(!p("a").exists());
        assert_eq!(fs::read_to_string(p("b")).unwrap(), "A");
        assert_eq!(fs::read_to_string(p("c")).unwrap(), "B");
    }
}

#[cfg(unix)]
#[test]
fn hard_link_alias_cannot_consume_another_renames_output() {
    for reverse in [false, true] {
        let Some(dir) = case_insensitive_dir() else {
            return;
        };
        let p = |name: &str| dir.path().join(name);
        for name in ["a", "b", "c"] {
            fs::write(p(name), name).unwrap();
        }
        fs::hard_link(p("a"), p("other-link")).unwrap();
        let mut pairs = [("a", "x"), ("b", "a"), ("A", "c"), ("c", "z")]
            .map(|(source, target)| (p(source), p(target)));
        if reverse {
            pairs.reverse();
        }
        assert!(
            Renamer::from_iter(pairs.clone())
                .prepare()
                .into_plan()
                .is_err()
        );
        let (plan, rejections) = Renamer::from_iter(pairs).prepare().into_parts();
        assert_eq!(rejections.len(), 1);
        assert_eq!(rejections[0].renames.len(), 1);
        assert_eq!(rejections[0].renames[0].source, p("A"));
        assert!(matches!(
            &rejections[0].reason,
            nominal::RejectionReason::Plan(PlanError::ResolvePath { source, .. })
                if source.kind() == std::io::ErrorKind::InvalidInput
        ));
        assert_eq!(plan.len(), 3);
        plan.apply().unwrap();
        assert_eq!(fs::read_to_string(p("a")).unwrap(), "b");
        assert_eq!(fs::read_to_string(p("x")).unwrap(), "a");
        assert_eq!(fs::read_to_string(p("z")).unwrap(), "c");
        assert_eq!(fs::read_to_string(p("other-link")).unwrap(), "a");
        assert!(!p("c").exists());
    }
}

#[cfg(unix)]
#[test]
fn rejected_hard_link_alias_keeps_dependent_renames_blocked() {
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let p = |name: &str| dir.path().join(name);
    for name in ["a", "b"] {
        fs::write(p(name), name).unwrap();
    }
    // Even with just one link in this directory, require the stored spelling.
    fs::create_dir(p("links")).unwrap();
    fs::hard_link(p("a"), p("links/other")).unwrap();
    let (plan, rejections) = Renamer::from_iter([(p("A"), p("x")), (p("b"), p("a"))])
        .prepare()
        .into_parts();
    assert!(plan.is_empty());
    assert_eq!(rejections.iter().map(|r| r.renames.len()).sum::<usize>(), 2);
    assert_eq!(fs::read_to_string(p("a")).unwrap(), "a");
    assert_eq!(fs::read_to_string(p("b")).unwrap(), "b");
}

#[cfg(unix)]
#[test]
fn batched_hard_link_checks_keep_exact_names_through_parent_aliases() {
    for reverse in [false, true] {
        let Some(dir) = case_insensitive_dir() else {
            return;
        };
        let p = |name: &str| dir.path().join(name);
        fs::create_dir(p("folder")).unwrap();
        fs::write(p("folder/a"), "a").unwrap();
        fs::hard_link(p("folder/a"), p("folder/b")).unwrap();
        let mut pairs = [
            (p("folder/a"), p("x")),
            (p("FOLDER/b"), p("y")),
            (p("FOLDER/A"), p("z")),
        ];
        if reverse {
            pairs.reverse();
        }
        let (plan, rejections) = Renamer::from_iter(pairs).prepare().into_parts();
        assert_eq!(rejections.len(), 1);
        assert_eq!(rejections[0].renames.len(), 1);
        assert_eq!(rejections[0].renames[0].source, p("FOLDER/A"));
        assert_eq!(plan.len(), 2);
        plan.apply().unwrap();
        assert_eq!(fs::read_to_string(p("x")).unwrap(), "a");
        assert_eq!(fs::read_to_string(p("y")).unwrap(), "a");
        assert!(!p("z").exists());
        assert!(fs::read_dir(p("folder")).unwrap().next().is_none());
    }
}

#[test]
fn case_alias_conflicts_propagate() {
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let p = |name: &str| dir.path().join(name);
    for name in ["a", "b", "c"] {
        fs::write(p(name), name).unwrap();
    }
    let (plan, conflicts) = Renamer::from_iter([(p("a"), p("b")), (p("B"), p("c"))])
        .prepare()
        .into_parts();
    assert_eq!(conflicts.len(), 2);
    assert!(plan.is_empty());
    for name in ["a", "b", "c"] {
        assert_eq!(fs::read_to_string(p(name)).unwrap(), name);
    }
}

#[test]
fn existing_case_aliases_reject_duplicates_and_cycles() {
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let p = |name: &str| dir.path().join(name);
    fs::write(p("a"), "A").unwrap();
    fs::write(p("b"), "B").unwrap();
    let plan = |pairs: [(&str, &str); 2]| {
        Renamer::from_iter(pairs.map(|(a, b)| (p(a), p(b))))
            .prepare()
            .into_plan()
            .map_err(plan_error)
    };
    assert!(matches!(
        plan([("a", "c"), ("A", "d")]),
        Err(PlanError::DuplicateSource { .. })
    ));
    assert!(matches!(
        plan([("a", "b"), ("c", "B")]),
        Err(PlanError::DuplicateTarget { .. })
    ));
    assert!(matches!(
        plan([("a", "b"), ("B", "A")]),
        Err(PlanError::Cycle { .. })
    ));
}

#[test]
fn case_only_rename_is_not_a_cycle_or_noop() {
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let p = |name: &str| dir.path().join(name);
    fs::write(p("lower"), "data").unwrap();
    let mut plan = Renamer::from_iter([(p("lower"), p("LOWER"))])
        .prepare()
        .into_plan()
        .unwrap();
    assert_eq!(plan.len(), 1);
    assert!(plan.reject_conflicts().is_empty());
    plan.apply().unwrap();
    assert_eq!(fs::read_to_string(p("LOWER")).unwrap(), "data");
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["LOWER"]);
}

#[test]
fn missing_source_cannot_consume_another_renames_case_alias() {
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let p = |name: &str| dir.path().join(name);
    fs::write(p("source"), "original").unwrap();
    let pairs = [(p("source"), p("a")), (p("A"), p("z"))];
    assert!(
        Renamer::from_iter(pairs.clone())
            .prepare()
            .into_plan()
            .is_err()
    );
    assert_eq!(fs::read_to_string(p("source")).unwrap(), "original");
    assert!(!p("a").exists());
    let (plan, rejections) = Renamer::from_iter(pairs).prepare().into_parts();
    assert_eq!(rejections.len(), 1);
    assert_eq!(rejections[0].renames[0].source, p("A"));
    assert!(matches!(
        &rejections[0].reason,
        nominal::RejectionReason::Filesystem(nominal::FsError::Inspect { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound
    ));
    assert_eq!(plan.len(), 1);
    plan.apply().unwrap();
    assert_eq!(fs::read_to_string(p("a")).unwrap(), "original");
    assert!(!p("z").exists());
}

#[test]
fn parent_case_aliases_share_missing_destinations() {
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let p = |name: &str| dir.path().join(name);
    fs::create_dir(p("folder")).unwrap();
    let error = Renamer::from_iter([
        (p("a"), p("folder/new/file")),
        (p("b"), p("FOLDER/new/file")),
    ])
    .prepare()
    .into_plan()
    .map_err(plan_error)
    .unwrap_err();
    assert!(matches!(error, PlanError::DuplicateTarget { .. }));
    let error = Renamer::from_iter([(p("folder"), p("moved")), (p("b"), p("FOLDER/new/file"))])
        .prepare()
        .into_plan()
        .map_err(plan_error)
        .unwrap_err();
    assert!(matches!(error, PlanError::OverlappingPaths { .. }));
}

#[cfg(unix)]
#[test]
fn dangling_symlink_case_aliases_form_chains() {
    use std::os::unix::fs::symlink;
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let p = |name: &str| dir.path().join(name);
    fs::write(p("a"), "A").unwrap();
    symlink("missing", p("b")).unwrap();
    let mut plan = Renamer::from_iter([(p("a"), p("b")), (p("B"), p("c"))])
        .prepare()
        .into_plan()
        .unwrap();
    assert!(plan.reject_conflicts().is_empty());
    plan.apply().unwrap();
    assert_eq!(fs::read_to_string(p("b")).unwrap(), "A");
    assert_eq!(
        fs::read_link(p("c")).unwrap(),
        std::path::Path::new("missing")
    );
}

#[test]
fn case_alias_parents_do_not_create_false_conflicts() {
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let p = |name| dir.path().join(name);
    fs::create_dir(p("folder")).unwrap();
    fs::write(p("folder/a"), "data").unwrap();
    let mut plan = Renamer::from_iter([(p("folder/a"), p("FOLDER/A"))])
        .prepare()
        .into_plan()
        .unwrap();
    assert!(plan.reject_conflicts().is_empty());
    plan.apply().unwrap();
    assert_eq!(fs::read_to_string(p("folder/A")).unwrap(), "data");
}

#[test]
fn parent_case_alias_noops_do_not_reject_real_moves() {
    for reverse in [false, true] {
        let Some(dir) = case_insensitive_dir() else {
            return;
        };
        let p = |name: &str| dir.path().join(name);
        fs::create_dir(p("folder")).unwrap();
        fs::write(p("folder/file"), "data").unwrap();
        // Sharing an inode with a distinct entry must not prevent recognizing
        // the no-op: only the identity of the parent and the entry name matter.
        fs::hard_link(p("folder/file"), p("hard-link")).unwrap();
        let mut pairs = [
            (p("folder/file"), p("FOLDER/file")),
            (p("folder/file"), p("moved")),
        ];
        if reverse {
            pairs.reverse();
        }
        let plan = Renamer::from_iter(pairs).prepare().into_plan().unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan.iter().next().unwrap().target.original, &p("moved"));
        plan.apply().unwrap();
        assert!(!p("folder/file").exists());
        assert_eq!(fs::read_to_string(p("moved")).unwrap(), "data");
        assert_eq!(fs::read_to_string(p("hard-link")).unwrap(), "data");
    }
}

#[test]
fn parent_case_alias_noop_does_not_vacate_an_occupied_target() {
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let p = |name: &str| dir.path().join(name);
    fs::create_dir(p("folder")).unwrap();
    fs::write(p("folder/file"), "existing").unwrap();
    fs::write(p("incoming"), "incoming").unwrap();
    let (plan, rejections) = Renamer::from_iter([
        (p("folder/file"), p("FOLDER/file")),
        (p("incoming"), p("folder/file")),
    ])
    .prepare()
    .into_parts();
    assert!(plan.is_empty());
    assert_eq!(rejections.len(), 1);
    assert_eq!(rejections[0].renames.len(), 1);
    assert_eq!(rejections[0].renames[0].source, p("incoming"));
    assert!(matches!(
        &rejections[0].reason,
        nominal::RejectionReason::Filesystem(nominal::FsError::TargetExists { .. })
    ));
    assert_eq!(fs::read_to_string(p("folder/file")).unwrap(), "existing");
    assert_eq!(fs::read_to_string(p("incoming")).unwrap(), "incoming");
}

#[cfg(unix)]
#[test]
fn parent_case_alias_noops_preserve_suffix_constraints() {
    for (source, target) in [
        ("folder/child", "FOLDER/child/."),
        ("folder/child/.", "FOLDER/child"),
    ] {
        let Some(dir) = case_insensitive_dir() else {
            return;
        };
        let p = |name: &str| dir.path().join(name);
        fs::create_dir_all(p("folder/child")).unwrap();
        fs::write(p("folder/child/file"), "data").unwrap();
        let plan = Renamer::from_iter([(p(source), p(target))])
            .prepare()
            .into_plan()
            .unwrap();
        assert_eq!(plan.len(), 1);
        assert!(plan.apply().is_err());
        assert_eq!(fs::read_to_string(p("folder/child/file")).unwrap(), "data");
    }
}

#[test]
fn case_only_directory_rename_preserves_contents_and_spelling() {
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let p = |name| dir.path().join(name);
    fs::create_dir(p("folder")).unwrap();
    fs::write(p("folder/file"), "data").unwrap();
    nominal::Rename::new(p("folder"), p("FOLDER"))
        .apply()
        .unwrap();
    assert_eq!(fs::read_to_string(p("FOLDER/file")).unwrap(), "data");
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["FOLDER"]);
}

#[cfg(unix)]
#[test]
fn case_only_symlink_rename_preserves_the_link_itself() {
    use std::os::unix::fs::symlink;
    for referent in ["missing", "file"] {
        let Some(dir) = case_insensitive_dir() else {
            return;
        };
        let p = |name| dir.path().join(name);
        fs::write(p("file"), "data").unwrap();
        symlink(referent, p("link")).unwrap();
        nominal::Rename::new(p("link"), p("LINK")).apply().unwrap();
        assert_eq!(
            fs::read_link(p("LINK")).unwrap(),
            std::path::Path::new(referent)
        );
        let mut names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["LINK", "file"]);
        assert_eq!(fs::read_to_string(p("file")).unwrap(), "data");
    }
}

#[cfg(unix)]
#[test]
fn invalid_case_alias_suffixes_leave_directory_contents_in_place() {
    for (source, target) in [("folder/.", "FOLDER"), ("folder", "FOLDER/.")] {
        let Some(dir) = case_insensitive_dir() else {
            return;
        };
        let p = |name: &str| dir.path().join(name);
        fs::create_dir(p("folder")).unwrap();
        fs::write(p("folder/file"), "data").unwrap();
        assert!(nominal::Rename::new(p(source), p(target)).apply().is_err());
        assert_eq!(fs::read_to_string(p("folder/file")).unwrap(), "data");
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["folder"]);
    }
}

#[cfg(unix)]
#[test]
fn case_only_directory_rename_does_not_require_writing_its_contents() {
    use std::os::unix::fs::PermissionsExt;
    let Some(dir) = case_insensitive_dir() else {
        return;
    };
    let source = dir.path().join("folder");
    let target = dir.path().join("FOLDER");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("file"), "data").unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o555)).unwrap();
    let result = nominal::Rename::new(&source, &target).apply();
    // Restore permissions for TempDir cleanup, even if the assertion fails.
    fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).unwrap();
    result.unwrap();
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["FOLDER"]);
    assert_eq!(fs::read_to_string(target.join("file")).unwrap(), "data");
}
