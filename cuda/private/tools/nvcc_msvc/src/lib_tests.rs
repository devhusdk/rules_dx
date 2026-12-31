use super::*;

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

#[test]
fn a_header_is_marked_only_when_a_system_directory_alone_can_have_found_it() {
    let spelled = |dirs: &[&str]| {
        dirs.iter()
            .flat_map(|dir| [format!(r"D:\x\{dir}"), (*dir).to_owned()])
            .map(|dir| backslashed(dir.trim_end_matches(r"\.").as_bytes()))
            .collect::<Vec<_>>()
    };
    let dirs = SearchDirs {
        system: spelled(&["external/msvc/include", "lib", "cuda/tests", "both", "."]),
        user: spelled(&[".", "lib/include", "both"]),
    };
    let app = r"D:\x\app\a.cu";
    let msvc = r"D:\x\external\msvc\include";
    let crt = &format!("{msvc}\\crt/host_config.h");
    for (includers, path, system) in [
        (&[app][..], app, false),
        (&[app], &format!("{msvc}\\xutility"), true),
        (&[app], crt, true),
        (&[app, crt], &format!("{msvc}\\crt\\host_defines.h"), true),
        (&[app], &format!("{msvc}\\crt\\host_defines.h"), false),
        (&[app], r"D:\x\external\msvc\include_next\a.h", false),
        (&[app], r"D:\x\lib\b.h", true),
        (&[app, r"D:\x\lib\b.h"], r"D:\x\lib\inner.h", true),
        (&[app], r"D:\x\lib\include\b.h", false),
        (&[app], r"D:\x\app\include\b.h", false),
        (&[app], r"D:\x\lib/a.h", false),
        (&[app, r"D:\x\lib/a.h"], r"D:\x\lib\inner.h", false),
        (&[app, r"D:\x\lib/a.h", crt], r"D:\x\lib\inner.h", false),
        (&[app], r"D:\x\both\b.h", false),
        (&[app], r"D:\x\b.h", false),
        (&[r"D:\x\a.cu"], crt, true),
        (&[r"D:\x\cuda\tests\a.cu"], r"D:\x\cuda\tests\dep.h", false),
        (
            &[r"D:\x\cuda\tests\sub\a.cu"],
            r"D:\x\cuda\tests\sub\inner/dep.h",
            false,
        ),
        (&["app/a.cu"], r"external/msvc/include\cstddef", true),
        (&["cuda/tests/a.cu"], "cuda/tests/a.cu", false),
        (&["a.cu"], r".\cuda/tests/dep.h", false),
    ] {
        for (indent, ending) in [("", "\n"), ("    ", "\r\n"), ("", "")] {
            let directive = |file: &str| format!("#line 1 \"{}\"", file.replace('\\', r"\\"));
            let line = directive(path);
            let text = format!(
                "{}\n{indent}{line}{ending}",
                includers
                    .iter()
                    .map(|file| directive(file))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            let marked = mark_system_headers(text.as_bytes(), &dirs);
            let marked = String::from_utf8_lossy(&marked);
            let expected = if system {
                format!("\n{} 3{ending}", line.replace("#line", "#"))
            } else {
                format!("\n{indent}{line}{ending}")
            };
            assert!(
                marked.ends_with(&expected),
                "{path} from {includers:?}: {marked}"
            );
        }
    }
}

#[test]
fn every_other_line_stays_as_it_is() {
    let dirs = SearchDirs {
        system: vec![b"sys".to_vec()],
        user: Vec::new(),
    };
    let text = "#line 1 \"app\\\\a.cu\"\r\n#line 5\n#pragma message(\"a\")\nint line = 1; \"b\"\nconst char *kernel = R\"(\n  #line 1 \"kernel.cu\"\n)\";\n";
    assert_eq!(
        String::from_utf8_lossy(&mark_system_headers(text.as_bytes(), &dirs)),
        text
    );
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
        "-Ijoined",
        "-isystem",
        "cuda/include",
    ]);
    let expanded = os(&[
        &format!("-Xcompiler=/pathmap:{}=.", root.display()),
        "-I",
        "user",
        "-Ijoined",
        "-isystem",
        "cuda/include",
    ]);
    let real = |path: [&str; 3]| {
        let name = format!("{}{EXE_SUFFIX}", path[2]);
        root.join(path[0]).join(path[1]).join(name).into_os_string()
    };
    let both = |dirs: &[&str]| {
        let spelled = dirs
            .iter()
            .flat_map(|dir| [root.join(dir).components().collect(), PathBuf::from(dir)]);
        env::join_paths(spelled).expect("dirs")
    };
    assert_eq!(
        launch(args.clone(), &host(Some("nvvm/bin"))),
        Ok(Plan {
            args: expanded.clone(),
            env: vec![
                (CICC_PATH, own_dir.clone().into_os_string()),
                (CICC, real(["nvvm", "bin", "cicc"])),
                (CUDAFE, real(["cuda", "bin", "cudafe++"])),
                (
                    SYSTEM_INCLUDES,
                    both(&["msvc/include", "sdk/ucrt", "cuda/include"])
                ),
                (USER_INCLUDES, both(&["user", "joined"])),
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
