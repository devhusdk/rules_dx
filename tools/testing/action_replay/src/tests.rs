use super::{
    Link, Outputs, Sandboxes, Surroundings, config_stripped, different, flag,
    is_mapped_at_execution, is_path_mapped, is_written_mapped, keep_pair, link_input, quoted,
    replay, run_each, same_output, short_base, staged_outputs, text, with_files_of_trees,
};
use dx_os_sys_core::fs::is_link;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

#[cfg(unix)]
const SHELL: [&str; 2] = ["/bin/sh", "-c"];
#[cfg(windows)]
const SHELL: [&str; 2] = ["cmd.exe", "/c"];

fn entries(dir: &Path) -> BTreeMap<PathBuf, String> {
    let mut found = BTreeMap::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(next) = dirs.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            let shown = if kind.is_dir() {
                let permissions = entry.metadata().unwrap().permissions();
                dirs.push(path.clone());
                format!("directory, read-only: {}", permissions.readonly())
            } else if kind.is_symlink() {
                format!("link to {}", fs::read_link(&path).unwrap().display())
            } else {
                format!("file with {}", fs::read_to_string(&path).unwrap())
            };
            let _new = found.insert(path.strip_prefix(dir).unwrap().to_path_buf(), shown);
        }
    }
    found
}

struct Reuse {
    case: &'static str,
    depth: usize,
    first: &'static [&'static str],
    tamper: fn(&Path),
    last: &'static [&'static str],
    kept: &'static [&'static str],
    used: usize,
}

#[test]
fn a_used_sandbox_keeps_untouched_inputs_and_matches_a_new_one() {
    const A: &str = "external/r/a/in";
    const B: &str = "external/r/b/in";
    const C: &str = "external/r/c/in";
    const D: &str = "external/r/d/in";
    const SDK: &str = "external/r/kit/sdk";
    const HEADER: &str = "external/r/kit/sdk/usr/a.h";
    const LIBRARY: &str = "external/r/kit/sdk/lib/c.h";
    let untouched = Reuse {
        case: "untouched",
        depth: 0,
        first: &[A, B, C],
        tamper: |_root| {},
        last: &[A, B, D],
        kept: &[A, B],
        used: 0,
    };
    let cases = [
        Reuse {
            case: "new files and an empty directory",
            tamper: |root| {
                dx_testing::write(&root.join("external/r/a/made"), "made");
                fs::create_dir_all(root.join("external/r/empty/inner")).unwrap();
            },
            kept: &[B],
            ..untouched
        },
        Reuse {
            case: "one input renamed to another",
            tamper: |root| fs::rename(root.join(B), root.join(A)).unwrap(),
            last: &[A, B, C],
            kept: &[C],
            ..untouched
        },
        Reuse {
            case: "an input replaced with its old time",
            tamper: |root| {
                let path = root.join(A);
                let time = fs::metadata(&path).unwrap().modified().unwrap();
                fs::remove_file(&path).unwrap();
                fs::write(&path, "stale").unwrap();
                let file = fs::File::options().write(true).open(&path).unwrap();
                file.set_modified(time).unwrap();
            },
            kept: &[B],
            ..untouched
        },
        Reuse {
            case: "a read-only directory",
            tamper: |root| {
                let repo = root.join("external/r");
                let mut permissions = fs::metadata(&repo).unwrap().permissions();
                permissions.set_readonly(true);
                fs::set_permissions(&repo, permissions).unwrap();
            },
            ..untouched
        },
        Reuse {
            case: "a directory input",
            first: &[A, SDK, C],
            last: &[A, SDK, D],
            kept: &[A, SDK],
            ..untouched
        },
        Reuse {
            case: "a directory input with a long path",
            depth: 60,
            first: &[A, SDK, C],
            last: &[A, SDK, D],
            kept: &[A, SDK],
            ..untouched
        },
        Reuse {
            case: "a directory around an input of the action before",
            first: &[A, B, HEADER],
            last: &[A, B, SDK, HEADER],
            ..untouched
        },
        Reuse {
            case: "a directory after the input inside it",
            first: &[A, B, SDK, HEADER],
            last: &[A, B, HEADER, SDK],
            ..untouched
        },
        Reuse {
            case: "a sandbox that is gone",
            tamper: |root| fs::remove_dir_all(root).unwrap(),
            kept: &[],
            used: 1,
            ..untouched
        },
        untouched,
    ];
    let mut found = Vec::new();
    let mut wanted = Vec::new();
    for reuse in cases {
        let scratch = dx_test_scratch::tempdir("replay-reuse");
        let staged: PathBuf = iter::once(scratch.path().join("staged"))
            .chain(iter::repeat_n(PathBuf::from("deep"), reuse.depth))
            .collect();
        for path in [A, B, C, D, HEADER, LIBRARY] {
            dx_testing::write(&staged.join(path), path);
        }
        let originals = entries(&staged);
        let manifest = json!({"staged": staged});
        let run = |sandboxes: &Sandboxes<'_>, inputs: &[&str]| {
            let inputs: Vec<_> = inputs
                .iter()
                .map(|path| json!([path, path, false, false]))
                .collect();
            let action = json!({
                "argv": [SHELL[0], SHELL[1], "echo done> out"],
                "inputs": inputs,
                "maps_paths": false,
                "mnemonic": "Make",
                "outputs": [["out", false]],
            });
            replay(&action, &manifest, sandboxes, &Surroundings::AsBuilt).unwrap()
        };
        let base = scratch.path().join("base");
        let sandboxes = Sandboxes::new(&base);
        drop(run(&sandboxes, reuse.first));
        let root = base.join(reuse.used.to_string());
        let changed = |path: &str| {
            let dir = root.join(path);
            let dir = fs::metadata(dir.parent().unwrap())?;
            dir.modified()
        };
        (reuse.tamper)(&base.join("0"));
        let times: Vec<_> = reuse
            .kept
            .iter()
            .map(|path| changed(path).unwrap())
            .collect();
        let outputs = run(&sandboxes, reuse.last);
        let kept: Vec<_> = reuse
            .kept
            .iter()
            .zip(times)
            .filter(|(path, time)| changed(path).is_ok_and(|now| now == *time))
            .map(|(path, _time)| *path)
            .collect();
        let new_base = scratch.path().join("new");
        let new_outputs = run(&Sandboxes::new(&new_base), reuse.last);
        let count = sandboxes.made.load(Ordering::Relaxed);
        found.push((
            reuse.case,
            kept,
            count,
            outputs,
            entries(&root),
            entries(&staged),
        ));
        wanted.push((
            reuse.case,
            reuse.kept.to_vec(),
            reuse.used + 1,
            new_outputs,
            entries(&new_base.join("0")),
            originals,
        ));
    }
    assert_eq!(found, wanted);
}

#[test]
fn a_file_without_a_usable_id_is_never_surely_the_same() {
    for (left, right, is_same) in [
        ((1, 7), (1, 7), true),
        ((1, 7), (1, 8), false),
        ((1, 7), (2, 7), false),
        ((1, 0), (1, 0), false),
        ((1, u64::MAX), (1, u64::MAX), false),
    ] {
        let [left, right] = [left, right].map(Link::SameFile);
        assert_eq!(left.is_surely(&right), is_same, "{left:?} {right:?}");
    }
}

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
fn an_output_that_names_cfg_shows_a_command_mapped_only_as_it_ran() {
    let scratch = dx_test_scratch::tempdir("replay-written-mapped");
    for (name, content) in [
        ("forward", "a bazel-out/cfg/bin/x"),
        ("backward", "a bazel-out\\cfg\\bin\\x"),
        ("tree/file", "a bazel-out/cfg/bin/x"),
        ("unmapped", "a bazel-out/k8/bin/x"),
    ] {
        dx_testing::write(&scratch.path().join("bazel-out/k8/bin").join(name), content);
    }
    let is_mapped = |maps_paths: bool, arg: &str, output: &str| {
        let action = json!({
            "outputs": [[format!("bazel-out/k8/bin/{output}"), false]],
            "maps_paths": maps_paths,
        });
        is_written_mapped(&action, &[arg.to_owned()], |path| {
            Ok(scratch.path().join(path))
        })
        .unwrap()
    };
    let unmapped_arg = "bazel-out/k8/bin/out";
    for name in ["forward", "backward", "tree"] {
        assert!(is_mapped(true, unmapped_arg, name), "{name}");
    }
    assert!(!is_mapped(true, unmapped_arg, "unmapped"));
    assert!(!is_mapped(false, unmapped_arg, "forward"));
    assert!(!is_mapped(
        true,
        "-fdebug-prefix-map=a=bazel-out/cfg/",
        "forward"
    ));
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
fn a_tree_is_listed_file_by_file_in_the_form_the_command_takes() {
    let scratch = dx_test_scratch::tempdir("replay-trees");
    let tree = "bazel-out/cfg/bin/pkg/gen";
    for file in ["b/B.x", "b-c.x", "A.x"] {
        dx_testing::write(&scratch.path().join(tree).join(file), file);
    }
    let zipper = "external/bazel_tools/zipper";
    let other = "external/other/tool";
    for (program, mnemonic, listed) in [
        (
            zipper,
            "Srcjar",
            vec![
                format!("A.x={tree}/A.x"),
                format!("b-c.x={tree}/b-c.x"),
                format!("b/B.x={tree}/b/B.x"),
            ],
        ),
        (
            other,
            "CppArchive",
            vec![
                format!("{tree}/A.x"),
                format!("{tree}/b-c.x"),
                format!("{tree}/b/B.x"),
            ],
        ),
        (other, "CppCompile", vec![tree.to_owned()]),
    ] {
        let head = [program, "c", "out"].map(str::to_owned).to_vec();
        let argv = [head.clone(), vec![tree.to_owned()]].concat();
        assert_eq!(
            with_files_of_trees(scratch.path(), mnemonic, argv).unwrap(),
            [head, listed].concat(),
            "{program} {mnemonic}"
        );
    }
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

#[test]
fn a_param_file_is_written_where_bazel_writes_it() {
    let scratch = dx_test_scratch::tempdir("replay-params");
    let staged = scratch.path().join("staged");
    fs::create_dir_all(&staged).unwrap();
    let show = if cfg!(windows) {
        "copy bazel-out\\cfg\\out.params bazel-out\\cfg\\out & rem"
    } else {
        "cp bazel-out/cfg/out.params bazel-out/cfg/out"
    };
    let action = json!({
        "argv": [SHELL[0], SHELL[1], show, "/nologo", "/DGREETING=a b"],
        "inputs": [],
        "maps_paths": false,
        "mnemonic": "CppCompile",
        "outputs": [["bazel-out/cfg/out", false]],
        "param_file": {"head": 2, "path": "bazel-out/cfg/out.params", "prefix": "@", "quoted": true, "tail": 0},
    });
    let outputs = replay(
        &action,
        &json!({"staged": staged}),
        &Sandboxes::new(&scratch.path().join("base")),
        &Surroundings::AsBuilt,
    )
    .unwrap();
    assert_eq!(
        outputs,
        Outputs::from([(
            "bazel-out/cfg/out".to_owned(),
            b"/nologo\n\"/DGREETING=a b\"".to_vec()
        )])
    );
}

#[test]
fn another_host_has_manifests_in_the_root_beside_the_declared_ones() {
    let scratch = dx_test_scratch::tempdir("replay-undeclared");
    let staged = scratch.path().join("staged");
    fs::create_dir_all(&staged).unwrap();
    fs::write(staged.join("go.mod"), "module declared\n").unwrap();
    let show = if cfg!(windows) {
        "copy /b go.mod + package.json out & rem"
    } else {
        "cat go.mod package.json > out"
    };
    let outputs = replay(
        &json!({
            "argv": [SHELL[0], SHELL[1], show],
            "inputs": [["go.mod", "go.mod", false, false]],
            "maps_paths": false,
            "mnemonic": "Show",
            "outputs": [["out", false]],
        }),
        &json!({"staged": staged}),
        &Sandboxes::new(&scratch.path().join("base")),
        &Surroundings::OtherHost,
    )
    .unwrap();
    assert_eq!(
        outputs,
        Outputs::from([(
            "out".to_owned(),
            b"module declared\n{\"type\": \"module\"}\n".to_vec()
        )])
    );
}

#[test]
fn a_param_file_argument_is_quoted_for_windows() {
    for (arg, line) in [
        ("/nologo", "/nologo"),
        ("", "\"\""),
        (r"C:\a\", r"C:\a\"),
        (r"C:\a b\", r#""C:\a b\\""#),
        (r#"/DX="a""#, r#""/DX=\"a\"""#),
        (r#"/DX=\"a\""#, r#""/DX=\\\"a\\\"""#),
    ] {
        assert_eq!(quoted(arg), line, "{arg}");
    }
}
