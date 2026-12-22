#[cfg(test)]
mod tests {
    use documentation_ir::encode_shard;
    use documentation_ir::proto::{DocIr, Symbol};
    use dx_testing::CommandExt as _;
    use std::process::Command;

    #[test]
    fn the_command_exits_by_verdict_and_names_the_problem_on_stderr() {
        let scratch = dx_test_scratch::tempdir("dx-site-check");
        let write = |name: &str, contents: &[u8]| {
            dx_testing::write(&scratch.path().join(name), contents);
        };
        let shard = DocIr {
            language: "rust".to_owned(),
            package: "demo".to_owned(),
            symbols: vec![Symbol {
                id: "rust:demo:T".to_owned(),
                ..Symbol::default()
            }],
        };
        write("shard.ir.pb", &encode_shard(&shard).expect("encode"));
        write("book.toml", b"[book]\ntitle = \"demo\"\n");
        write("api.md", b"# API\n\n- [`demo::T`](api/rust/demo/T.md)\n");
        write("guide.md", b"# Guide\n");
        write("broken.md", b"# Broken\n\nSee [gone](missing.md).\n");
        let site = |prose| {
            [
                "--book",
                "book.toml",
                "--api",
                "api.md",
                "--shard",
                "shard.ir.pb",
                "--prose",
                prose,
            ]
        };
        for (args, code, detail) in [
            (&site("guide.md")[..], 0i32, ""),
            (
                &site("broken.md")[..],
                1i32,
                "docs_site: dangling link 'missing.md'",
            ),
            (
                &["--nope", "book.toml"][..],
                2i32,
                "site_check: unknown argument '--nope'",
            ),
        ] {
            let output = Command::new(dx_testing::env_file("DX_SITE_CHECK"))
                .arg("site_check")
                .args(args)
                .current_dir(scratch.path())
                .run_output()
                .expect("run site_check");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(code), "{args:?}: {stderr}");
            assert!(stderr.contains(detail), "{args:?}: {stderr}");
        }
    }
}
