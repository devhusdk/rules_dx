use super::{
    Outputs, config_stripped, different, flag, is_mapped_at_execution, is_path_mapped, keep_pair,
    link_input, run_each, same_output, short_base, staged_outputs, text, zip_entries,
};
use dx_os_sys_core::fs::is_link;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;

#[test]
fn a_command_that_names_its_own_output_directory_is_not_path_mapped() {
    let outputs = json!([["bazel-out/k8-fastbuild/bin/a.o", false]]);
    let is_mapped = |argv: &[&str]| {
        let argv: Vec<String> = argv.iter().map(ToString::to_string).collect();
        is_path_mapped(&argv, &outputs)
    };
    assert!(is_mapped(&["cc", "-o", "bazel-out/cfg/bin/a.o"]));
    assert!(!is_mapped(&["cc", "-o", "bazel-out/k8-fastbuild/bin/a.o"]));
    assert!(!is_mapped(&[
        "nvcc",
        "-fdebug-prefix-map=bazel-out/k8-fastbuild/bin=bazel-out/cfg/bin",
        "-o",
        "bazel-out/k8-fastbuild/bin/a.o",
    ]));
}

#[test]
fn an_action_is_mapped_late_when_inputs_that_share_a_mapped_path_are_alike() {
    let scratch = dx_test_scratch::tempdir("mapped-late");
    for (path, content) in [
        ("k8/bin/same", "a"),
        ("k8-exec/bin/same", "a"),
        ("k8/bin/other", "a"),
        ("k8-exec/bin/other", "b"),
        ("k8/bin/tree/file", "a"),
        ("k8-exec/bin/tree/file", "a"),
        ("k8-exec/bin/tree/extra", "a"),
    ] {
        let file = scratch.path().join("bazel-out").join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    let is_mapped = |maps_paths: bool, inputs: &[&str], output: &str| {
        let inputs: Vec<_> = inputs
            .iter()
            .map(|input| json!([format!("bazel-out/{input}"), "", false, false]))
            .collect();
        let action = json!({
            "inputs": inputs,
            "outputs": [[format!("bazel-out/{output}"), false]],
            "maps_paths": maps_paths,
        });
        is_mapped_at_execution(&action, |path| Ok(scratch.path().join(path))).unwrap()
    };
    let same = ["k8/bin/same", "k8-exec/bin/same"];
    assert!(is_mapped(true, &same, "k8/bin/out"));
    assert!(!is_mapped(false, &same, "k8/bin/out"));
    assert!(!is_mapped(true, &same[..1], "k8/bin/out"));
    assert!(!is_mapped(true, &["k8-exec/bin/same"], "k8/bin/same"));
    for name in ["other", "tree"] {
        let both = [format!("k8/bin/{name}"), format!("k8-exec/bin/{name}")];
        let [target, exec] = both.each_ref().map(String::as_str);
        assert!(!is_mapped(
            true,
            &[same[0], same[1], target, exec],
            "k8/bin/out"
        ));
    }
}

#[test]
fn a_path_mapped_output_matches_its_unmapped_replay() {
    let bazel = b"bazel-out/cfg/bin/a.o: \\\n  bazel-out/cfg/bin/x/y.h\n";
    let replayed = b"bazel-out/k8-fastbuild/bin/a.o: \\\n  bazel-out/k8-opt-ST-1/bin/x/y.h\n";
    assert!(same_output(bazel, replayed));
    assert!(!same_output(
        b"bazel-out/cfg/bin/a.o",
        b"bazel-out/cfg/bin/b.o"
    ));
    assert_eq!(
        config_stripped(b"bazel-out/ bazel-out/k8"),
        b"bazel-out/ bazel-out/k8"
    );
}

#[test]
fn an_output_only_one_run_wrote_is_different() {
    let run = |files: &[(&str, &str)]| -> Outputs {
        files
            .iter()
            .map(|&(path, bytes)| (path.to_owned(), bytes.as_bytes().to_vec()))
            .collect()
    };
    let runs = [
        run(&[("same", "a"), ("changed", "a"), ("first", "a")]),
        run(&[("same", "a"), ("changed", "b"), ("second", "a")]),
    ];
    assert_eq!(
        different(&runs, same_output),
        ["changed", "first", "second"]
    );
}

#[test]
fn a_source_directory_is_one_link_beside_the_inputs_inside_it() {
    let scratch = dx_test_scratch::tempdir("replay-link");
    let files = ["sdk/lib/c.h", "sdk/usr/a.h", "sdk/usr/c++/b.h"];
    let source = scratch.path().join("source");
    for name in files {
        dx_testing::write(&source.join(name), name);
    }
    for (case, inputs, whole) in [
        ("outer_first", ["sdk", "sdk/usr/c++"], "sdk"),
        ("directory_first", ["sdk/usr/c++", "sdk"], "sdk/lib"),
        ("file_first", ["sdk/usr/a.h", "sdk"], "sdk/lib"),
    ] {
        let root = scratch.path().join(case);
        for input in inputs {
            link_input(&source.join(input), &root.join(input)).unwrap();
        }
        for name in files {
            assert_eq!(fs::read_to_string(root.join(name)).unwrap(), name, "{case}");
        }
        assert!(is_link(&root.join(whole)), "{case}: {whole} is one link");
    }
}

#[test]
fn a_tree_differs_in_each_file_that_is_changed_missing_or_extra() {
    let scratch = dx_test_scratch::tempdir("replay-tree");
    let action = json!({"outputs": [["out/tree", true], ["out/file", false]]});
    let outputs = |side: &str, files: &[(&str, &str)]| {
        for (name, bytes) in files {
            dx_testing::write(&scratch.path().join(side).join(name), bytes);
        }
        staged_outputs(&action, &json!({"staged": scratch.path().join(side)})).unwrap()
    };
    let bazel = [
        ("out/file", "a"),
        ("out/tree/changed", "a"),
        ("out/tree/missing", "a"),
        ("out/tree/sub/same", "a"),
    ];
    let replayed = [
        ("out/file", "a"),
        ("out/tree/changed", "b"),
        ("out/tree/extra", "a"),
        ("out/tree/sub/same", "a"),
    ];
    let equal = [outputs("first", &bazel), outputs("second", &bazel)];
    assert_eq!(equal[0].len(), bazel.len());
    assert_eq!(different(&equal, same_output), Vec::<&String>::new());
    let runs = [outputs("bazel", &bazel), outputs("replayed", &replayed)];
    assert_eq!(
        different(&runs, same_output),
        ["out/tree/changed", "out/tree/extra", "out/tree/missing"]
    );
    let kept = scratch.path().join("kept");
    keep_pair(&kept, "out/tree/changed", ["bazel", "replayed"], &runs).unwrap();
    assert_eq!(
        ["bazel/changed", "replayed/changed"].map(|name| dx_testing::read(&kept.join(name))),
        ["a", "b"]
    );
}

#[test]
fn a_dropped_base_leaves_the_other_bases_of_the_process() {
    let scratches = ["first", "second"].map(dx_test_scratch::tempdir);
    let [first, second] = scratches
        .each_ref()
        .map(|scratch| short_base(scratch.path()).unwrap());
    let kept = second.path().join("kept");
    dx_testing::write(&kept, "kept");
    drop(first);
    assert_eq!(dx_testing::read(&kept), "kept");
}

#[test]
fn an_output_bazel_did_not_stage_is_an_error() {
    let scratch = dx_test_scratch::tempdir("replay-missing");
    let action = json!({"outputs": [["out/file", false]]});
    let _missing = staged_outputs(&action, &json!({"staged": scratch.path()})).unwrap_err();
}

#[test]
fn every_job_runs_once_and_answers_in_order() {
    let squares: Vec<usize> = (0..100).map(|job| job * job).collect();
    assert_eq!(run_each(4, 100, |job| job * job), squares);
    assert_eq!(run_each(4, 0, |job| job), Vec::<usize>::new());
}

#[test]
fn every_worker_runs_a_job_and_no_other_thread_does() {
    let threads: HashSet<_> = run_each(2, 20, |_job| std::thread::current().id())
        .into_iter()
        .collect();
    assert_eq!(threads.len(), 2);
}

#[test]
fn a_zipped_tree_is_listed_file_by_file_under_its_path_in_the_tree() {
    let scratch = dx_test_scratch::tempdir("replay-zip");
    let tree = "bazel-out/cfg/bin/pkg/gen";
    for file in ["b/B.java", "b-c.java", "A.java"] {
        dx_testing::write(&scratch.path().join(tree).join(file), file);
    }
    let argv = |program: &str| {
        [program, "c", "out.srcjar", tree]
            .map(str::to_owned)
            .to_vec()
    };
    assert_eq!(
        zip_entries(scratch.path(), argv("external/bazel_tools/zipper")).unwrap(),
        [
            "external/bazel_tools/zipper".to_owned(),
            "c".to_owned(),
            "out.srcjar".to_owned(),
            format!("A.java={tree}/A.java"),
            format!("b-c.java={tree}/b-c.java"),
            format!("b/B.java={tree}/b/B.java"),
        ]
    );
    assert_eq!(
        zip_entries(scratch.path(), argv("external/other/tool")).unwrap(),
        argv("external/other/tool")
    );
}

#[cfg(unix)]
mod unix {
    use crate::{link, program_command, stage_input};
    use dx_os_sys_core::fs::{is_link, link_dir, link_file};
    use dx_process_core::capture::run_checked;
    use std::fs;
    use std::path::Path;

    #[test]
    fn only_a_workspace_source_is_a_copy() {
        let scratch = dx_test_scratch::tempdir("replay-stage");
        let root = scratch.path().join("root");
        for (exec_path, linked) in [
            ("pkg/a.txt", false),
            ("external/repo/a.txt", true),
            ("bazel-out/cfg/bin/a.txt", true),
        ] {
            let source = scratch.path().join("source").join(exec_path);
            dx_testing::write(&source, exec_path);
            let dest = root.join(exec_path);
            stage_input(exec_path, &source, &dest).unwrap();
            assert_eq!(fs::read_to_string(&dest).unwrap(), exec_path);
            assert_eq!(is_link(&dest), linked, "{exec_path}");
        }
    }

    #[test]
    fn a_tree_bazel_wrote_is_one_link_per_file_to_where_the_file_is() {
        let scratch = dx_test_scratch::tempdir("replay-tree");
        let real = scratch.path().join("real");
        for name in ["a.h", "sub/b.h", "elsewhere/c.h"] {
            dx_testing::write(&real.join("tree").join(name), name);
        }
        dx_testing::write(&real.join("target.h"), "linked.h");
        link_file(&real.join("target.h"), &real.join("tree/linked.h")).unwrap();
        let source = scratch.path().join("runfiles");
        link_dir(&real.join("tree"), &source).unwrap();
        let resolved = fs::canonicalize(&real).unwrap();
        for (case, earlier) in [("new", None), ("beside_a_file", Some("sub/b.h"))] {
            let root = scratch.path().join(case);
            let dest = root.join("bazel-out/tree");
            if let Some(name) = earlier {
                dx_testing::write(&dest.join(name), "earlier");
            }
            stage_input("bazel-out/tree", &source, &dest).unwrap();
            for (name, target) in [
                ("a.h", "tree/a.h"),
                ("sub/b.h", "tree/sub/b.h"),
                ("elsewhere/c.h", "tree/elsewhere/c.h"),
                ("linked.h", "target.h"),
            ] {
                let staged = dest.join(name);
                if earlier == Some(name) {
                    assert_eq!(fs::read_to_string(&staged).unwrap(), "earlier", "{case}");
                } else {
                    assert_eq!(
                        fs::read_link(&staged).unwrap(),
                        resolved.join(target),
                        "{case}"
                    );
                }
                assert!(!is_link(staged.parent().unwrap()), "{case}: {name}");
            }
        }
    }

    #[test]
    fn a_staged_program_runs_under_the_path_bazel_gives_it() {
        let scratch = dx_test_scratch::tempdir("replay-program");
        let root = scratch.path();
        let program = "external/tool/bin/sh";
        link(Path::new("/bin/sh"), &root.join(program)).unwrap();
        let mut command = program_command(root, program);
        let _command = command.current_dir(root).args(["-c", "echo \"$0\""]);
        let output = run_checked(&mut command, dx_test_wait::time_left()).unwrap();
        assert_eq!(output.stdout_text().trim(), program);
    }
}

#[test]
fn a_manifest_field_of_another_type_is_not_a_default() {
    for value in [json!(null), json!(1), json!([])] {
        for read in [
            |held: &Value| drop(text(held)),
            |held: &Value| {
                let _flag = flag(held);
            },
        ] {
            let _refused = std::panic::catch_unwind(|| read(&value)).unwrap_err();
        }
    }
    assert_eq!(text(&json!("a")), "a");
    assert!(flag(&json!(true)));
}
