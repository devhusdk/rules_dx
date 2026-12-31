use super::*;

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

#[test]
fn only_headers_found_through_a_system_directory_are_marked() {
    let dirs = [
        "external/msvc/include",
        r"D:\x\external\msvc\include",
        "cuda/tests",
        r"D:\x\cuda\tests",
    ]
    .map(PathBuf::from);
    for (source, path, system) in [
        (r"D:\\x\\app\\a.cu", r"D:\\x\\app\\a.cu", false),
        (
            r"D:\\x\\app\\a.cu",
            r"D:\\x\\external\\msvc\\include\\xutility",
            true,
        ),
        (
            r"D:\\x\\a.cu",
            r"D:\\x\\external\\msvc\\include\\crt/host_config.h",
            true,
        ),
        (
            r"D:\\x\\app\\a.cu",
            r"D:\\x\\external\\msvc\\include_next\\a.h",
            false,
        ),
        (r"D:\\x\\app\\a.cu", r"D:\\x\\cuda\\tests\\dep.h", true),
        (r"D:\\x\\app\\a.cu", r"D:\\x\\cuda/tests/dep.h", false),
        (
            r"D:\\x\\cuda\\tests\\a.cu",
            r"D:\\x\\cuda\\tests\\a.cu",
            false,
        ),
        (
            r"D:\\x\\cuda\\tests\\a.cu",
            r"D:\\x\\cuda\\tests\\dep.h",
            false,
        ),
        (
            r"D:\\x\\cuda\\tests\\sub\\a.cu",
            r"D:\\x\\cuda\\tests\\sub\\inner/dep.h",
            false,
        ),
        ("app/a.cu", r"external/msvc/include\\cstddef", true),
        ("cuda/tests/a.cu", "cuda/tests/a.cu", false),
        ("a.cu", r".\\cuda/tests/dep.h", false),
    ] {
        for (indent, ending) in [("", "\n"), ("    ", "\r\n"), ("", "")] {
            let start = format!("#line 1 \"{source}\"\nint a;\n");
            let text = format!("{start}{indent}#line 7 \"{path}\"{ending}");
            let marked = format!("{start}# 7 \"{path}\" 3{ending}");
            assert_eq!(
                String::from_utf8_lossy(&mark_system_headers(text.as_bytes(), &dirs)),
                if system { marked } else { text },
            );
        }
    }
}

#[test]
fn every_other_line_stays_as_it_is() {
    let text = "#line 1 \"app\\\\a.cu\"\r\n#line 5\n#pragma message(\"a\")\nint line = 1; \"b\"\nconst char *kernel = R\"(\n  #line 1 \"kernel.cu\"\n)\";\n";
    assert_eq!(
        String::from_utf8_lossy(&mark_system_headers(
            text.as_bytes(),
            &[PathBuf::from("sys")]
        )),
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
    let system = ["msvc/include", "sdk/ucrt", "cuda/include"]
        .into_iter()
        .flat_map(|dir| [root.join(dir).components().collect(), PathBuf::from(dir)]);
    let system = env::join_paths(system).expect("dirs");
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
