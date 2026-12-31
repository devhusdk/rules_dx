use super::*;

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

#[test]
fn only_headers_found_through_a_system_directory_are_marked() {
    let dirs = [
        PathBuf::from("external/msvc/include"),
        PathBuf::from("cuda/tests/"),
        PathBuf::new(),
    ];
    for (line, marked) in [
        (
            r#"#line 1 "external/msvc/include\\cstddef""#,
            r#"# 1 "external/msvc/include\\cstddef" 3"#,
        ),
        (
            r#"    #line 7 "external\\msvc/include\\sys/types.h""#,
            r#"# 7 "external\\msvc/include\\sys/types.h" 3"#,
        ),
        (
            r#"#line 2 "cuda/tests\\dep.h""#,
            r#"# 2 "cuda/tests\\dep.h" 3"#,
        ),
        (
            r#"#line 2 ".\\cuda/tests/dep.h""#,
            r#"# 2 ".\\cuda/tests/dep.h""#,
        ),
        (
            r#"#line 3 "D:\\x\\cuda\\tests\\dep.h""#,
            r#"# 3 "D:\\x\\cuda\\tests\\dep.h""#,
        ),
        (
            r#"#line 4 "external/msvc/include_next\\a.h""#,
            r#"# 4 "external/msvc/include_next\\a.h""#,
        ),
        ("#line 5", "#line 5"),
        (r#"#pragma message("a")"#, r#"#pragma message("a")"#),
        (r#"int line = 1; "b""#, r#"int line = 1; "b""#),
    ] {
        for ending in ["", "\n", "\r\n"] {
            let text = format!("{line}{ending}");
            assert_eq!(
                String::from_utf8_lossy(&mark_system_headers(text.as_bytes(), &dirs)),
                format!("{marked}{ending}"),
            );
        }
    }
}

#[test]
fn nvcc_finds_the_marking_front_ends_and_they_find_the_real_ones() {
    let root = env::temp_dir();
    let own_dir = root.join("launcher");
    let include = env::join_paths(["msvc/include", "sdk/ucrt"]).expect("INCLUDE");
    let host = |cicc_path: Option<&str>| Host {
        cicc_path: cicc_path.map(OsString::from),
        cwd: &root,
        include: Some(include.clone()),
        own_dir: &own_dir,
    };
    let args = os(&[
        "--",
        "cuda/bin/nvcc",
        "-Xcompiler=/pathmap:__BAZEL_EXECUTION_ROOT__=.",
        "-I",
        "user",
        "-isystem",
        "cuda/include",
    ]);
    let expanded = os(&[
        &format!("-Xcompiler=/pathmap:{}=.", root.display()),
        "-I",
        "user",
        "-isystem",
        "cuda/include",
    ]);
    let real = |path: [&str; 3]| {
        let name = format!("{}{EXE_SUFFIX}", path[2]);
        root.join(path[0]).join(path[1]).join(name).into_os_string()
    };
    let system = env::join_paths(["msvc/include", "sdk/ucrt", "cuda/include"]).expect("dirs");
    assert_eq!(
        launch(args.clone(), &host(Some("nvvm/bin"))),
        Ok(Plan {
            args: expanded.clone(),
            env: vec![
                (CICC_PATH, own_dir.clone().into_os_string()),
                (CICC, real(["nvvm", "bin", "cicc"])),
                (CUDAFE, real(["cuda", "bin", "cudafe++"])),
                (SYSTEM_INCLUDES, system),
            ],
            program: PathBuf::from("cuda/bin/nvcc"),
        })
    );
    assert_eq!(
        launch(args, &host(None)),
        Ok(Plan {
            args: expanded,
            env: Vec::new(),
            program: PathBuf::from("cuda/bin/nvcc"),
        }),
        "a device link runs no front end"
    );
}

#[test]
fn a_command_line_without_nvcc_after_the_separator_is_refused() {
    let cwd = Path::new("root");
    for args in [&[][..], &["--"], &["nvcc", "-c"]] {
        let host = Host {
            cicc_path: None,
            cwd,
            include: None,
            own_dir: cwd,
        };
        let planned = launch(os(args), &host);
        assert!(planned.is_err(), "{args:?}: {planned:?}");
    }
}
