#[cfg(test)]
mod tests {
    use dx_test_scratch::TempDir;
    use dx_testing::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, Output};

    struct Harness {
        scratch: TempDir,
    }

    impl Harness {
        fn new(name: &str, cquery: &str) -> Self {
            let harness = Self {
                scratch: dx_test_scratch::tempdir(name),
            };
            harness.stub(
                "bazel",
                &format!(
                    "echo \"$*\" >> calls\ncase \"$1\" in\n  info) echo \"$PWD/root\" ;;\n  cquery)\n    for target in \"$@\"; do :; done\n    {cquery}\n    ;;\nesac\n"
                ),
            );
            harness
        }

        fn stub(&self, tool: &str, body: &str) {
            dx_testing::shell_script(&self.work().join("bin").join(tool), body);
        }

        fn work(&self) -> &Path {
            self.scratch.path()
        }

        fn read(&self, path: &str) -> String {
            dx_testing::read(&self.work().join(path))
        }

        fn run(&self, script: &str, env: &[(&str, &str)]) -> Output {
            Command::new("bash")
                .arg(dx_testing::env_file(script))
                .current_dir(self.work())
                .env_clear()
                .env(
                    "PATH",
                    format!("{}:/usr/bin:/bin", self.work().join("bin").display()),
                )
                .env("RUNNER_TEMP", self.work())
                .env("GITHUB_OUTPUT", self.work().join("output"))
                .env("GITHUB_STEP_SUMMARY", self.work().join("summary"))
                .envs(env.iter().copied())
                .run_output()
                .unwrap_or_else(|error| panic!("run {script}: {error}"))
        }
    }

    fn assert_refused(done: &Output, reason: &str) {
        let stderr = dx_testing::exit_codes::stderr(done);
        assert_eq!(done.status.code(), Some(1i32), "{stderr}");
        assert!(stderr.contains(reason), "{stderr}");
    }

    fn listed(job: &str, platform: &str) -> Vec<[String; 2]> {
        dx_testing::read(&dx_testing::env_file("DX_RELEASE_ASSETS"))
            .lines()
            .map(|line| line.split(' ').map(str::to_owned).collect::<Vec<_>>())
            .filter(|words| words[0] == job && (platform.is_empty() || words[2] == platform))
            .map(|words| {
                [
                    words[3].clone(),
                    words.get(4).cloned().unwrap_or_default(),
                ]
            })
            .collect()
    }

    #[track_caller]
    fn assert_ships(harness: &Harness, out: &str, job: &str, platform: &str) {
        let mut shipped: Vec<String> = std::fs::read_dir(harness.work().join(out))
            .expect("read the output directory")
            .map(|entry| {
                entry
                    .expect("read an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        shipped.sort_unstable();
        let mut wanted: Vec<String> = listed(job, platform)
            .into_iter()
            .map(|[asset, _]| asset)
            .collect();
        wanted.sort_unstable();
        assert_eq!(shipped, wanted, "the {job} assets of cli/prebuilt/tools.bzl");
    }

    #[test]
    fn the_jars_job_builds_every_listed_jar() {
        let harness = Harness::new("jars", "echo \"${target##*:}\"");
        dx_test_scratch::write_file(
            harness.work(),
            "root/release_assets",
            &dx_testing::read(&dx_testing::env_file("DX_RELEASE_ASSETS")),
        );
        let jars = listed("jars", "");
        for [_, label] in &jars {
            let file = label.rsplit(':').next().unwrap_or(label);
            dx_test_scratch::write_file(harness.work(), &format!("root/{file}"), label);
        }
        harness.stub("unzip", "");
        dx_testing::assert_success(&harness.run("DX_JVM_TOOLS_SH", &[]));
        assert_ships(&harness, "jars-out", "jars", "");
        for [asset, label] in &jars {
            assert_eq!(&harness.read(&format!("jars-out/{asset}")), label);
        }
    }

    fn cells(verify: &str) -> Harness {
        let harness = Harness::new("cells", "echo \"${target##*:}\"");
        dx_testing::shell_script(
            &harness.work().join("root/release_cell"),
            &format!(
                "case \"$1\" in\n  version) echo 1.2.3 ;;\n  verify) echo \"checked $*\"; {verify} ;;\nesac\n"
            ),
        );
        harness
    }

    const CELL_ENV: &[(&str, &str)] = &[("SHA", "abc"), ("WORKFLOW_REF", "cells.yml@main")];

    #[test]
    fn verified_cells_become_the_job_outputs() {
        let harness = cells("exit 0");
        dx_testing::assert_success(&harness.run("DX_VERIFY_CELLS_SH", CELL_ENV));
        assert_eq!(
            harness.read("output"),
            "version=1.2.3\nsha=abc\nworkflow_ref=cells.yml@main\n"
        );
        let checked = harness.read("release-cells/verification.txt");
        assert_eq!(
            checked,
            format!(
                "checked verify --matrix {}/root/release_matrix --records release-cells --archives release-cells --sha abc --version 1.2.3 --workflow-ref cells.yml@main\n",
                harness.work().display()
            )
        );
        assert!(harness.read("summary").contains(&checked));
    }

    #[test]
    fn a_refused_cell_fails_the_job_after_the_report() {
        let harness = cells("exit 3");
        let done = harness.run("DX_VERIFY_CELLS_SH", CELL_ENV);
        assert_eq!(done.status.code(), Some(3i32));
        assert!(harness.read("summary").contains("checked verify"));
    }

    fn python(entries: &[&str]) -> Harness {
        let harness = Harness::new("python", "echo dx-mbake-linux-x86_64.tar.gz");
        for entry in entries {
            dx_test_scratch::write_file(harness.work(), &format!("tree/{entry}"), "");
        }
        dx_test_scratch::write_file(harness.work(), "root/keep", "");
        let packed = Command::new("tar")
            .args([
                "-czf",
                "root/dx-mbake-linux-x86_64.tar.gz",
                "-C",
                "tree",
                ".",
            ])
            .current_dir(harness.work())
            .run_output()
            .expect("run tar");
        dx_testing::assert_success(&packed);
        harness
    }

    #[test]
    fn a_python_archive_has_exactly_one_main_script() {
        let one = python(&[
            "site-packages/mbake_main.py",
            "site-packages/mbake/other_main.py",
        ]);
        dx_testing::assert_success(&one.run("DX_PYTHON_TOOLS_SH", &[]));
        assert!(one.read("calls").contains("determinism_check -- relocated"));
        for entries in [
            &["site-packages/mbake_main.py", "site-packages/other_main.py"][..],
            &["site-packages/mbake/main.py"][..],
        ] {
            assert_refused(
                &python(entries).run("DX_PYTHON_TOOLS_SH", &[]),
                "has no single site-packages/ main script",
            );
        }
    }

    const FORMATS: &str = "case \"$2\" in\n  *linux-x86_64) echo 'ELF 64-bit LSB executable, x86-64, statically linked' ;;\n  *linux-arm64) echo 'ELF 64-bit LSB executable, ARM aarch64, statically linked' ;;\n  *macos-arm64) echo 'Mach-O 64-bit arm64 executable' ;;\n  *macos-x86_64) echo 'Mach-O 64-bit x86_64 executable' ;;\n  *windows-x86_64) echo 'PE32+ executable (console) x86-64, for MS Windows' ;;\n  *windows-arm64) echo 'PE32+ executable (console) Aarch64, for MS Windows' ;;\nesac\n";

    fn go(formats: &str) -> Harness {
        let harness = Harness::new("go", "echo \"${target##*:}\"");
        for host in [
            "linux_x86_64",
            "linux_arm64",
            "macos_arm64",
            "macos_x86_64",
            "windows_x86_64",
            "windows_arm64",
        ] {
            dx_testing::shell_script(
                &harness.work().join(format!("root/dx_go_{host}")),
                "test \"${0##*/} $*\" = 'dx_modfmt -c'\n",
            );
        }
        harness.stub("file", formats);
        harness
    }

    #[test]
    fn every_go_binary_has_the_format_of_its_host() {
        let harness = go(FORMATS);
        dx_testing::assert_success(&harness.run("DX_GO_TOOLS_SH", &[]));
        assert_ships(&harness, "go-out", "go", "");
        let replaced = harness.read("go-out/dx-go-windows-arm64");
        assert!(replaced.contains("dx_modfmt"), "{replaced}");
        assert_refused(
            &go(&FORMATS.replace("Mach-O 64-bit arm64", "Mach-O 64-bit x86_64"))
                .run("DX_GO_TOOLS_SH", &[]),
            "dx-go-macos-arm64 is not arm64",
        );
    }

    fn haskell(readelf: &str) -> (Harness, Output) {
        let harness = Harness::new("haskell", "printf '%s\\n' wrapper.sh hpc_lcov");
        dx_testing::shell_script(&harness.work().join("root/hpc_lcov"), "");
        harness.stub("readelf", readelf);
        let done = harness.run("DX_HASKELL_TOOLS_SH", &[("PLATFORM", "linux_arm64")]);
        (harness, done)
    }

    #[test]
    fn a_linux_haskell_tool_is_static_and_uses_musl() {
        let (harness, done) = haskell("echo LOAD");
        dx_testing::assert_success(&done);
        assert_ships(&harness, "haskell-out", "haskell", "linux_arm64");
        assert_refused(&haskell("echo INTERP").1, "is dynamically linked");
        assert_refused(
            &haskell("echo .note.ABI-tag").1,
            "links glibc instead of musl",
        );
    }

    fn gmp_sources(mirrors: &str) -> (Harness, Output) {
        let harness = Harness::new("gmp", "");
        for path in [
            "haskell/private/toolchain/lgpl-3.0.txt",
            "haskell/pins.json",
            "haskell-out/keep",
        ] {
            dx_test_scratch::write_file(harness.work(), path, "");
        }
        dx_test_scratch::write_file(harness.work(), "pinned", "pinned");
        let sha256 = dx_testing::sha256_file(&harness.work().join("pinned")).expect("hash");
        harness.stub(
            "jq",
            &format!(
                "case \"$*\" in\n  *.sha256*) echo {sha256} ;;\n  *) printf '%s\\n' {mirrors} ;;\nesac\n"
            ),
        );
        harness.stub(
            "curl",
            "while [ \"$1\" != -o ]; do shift; done\ncase \"$3\" in\n  down) exit 22 ;;\n  *) printf '%s' \"$3\" > \"$2\" ;;\nesac\n",
        );
        let done = harness.run("DX_HASKELL_GMP_SOURCES_SH", &[]);
        (harness, done)
    }

    #[test]
    fn a_gmp_source_comes_from_the_first_mirror_that_serves_the_pinned_bytes() {
        let (harness, done) = gmp_sources("down changed pinned never");
        dx_testing::assert_success(&done);
        std::fs::remove_file(harness.work().join("haskell-out/keep")).expect("remove keep");
        assert_ships(&harness, "haskell-out", "haskell", "any");
        for source in ["source.tar.xz", "source.patch", "ghc-source.tar.xz"] {
            assert_eq!(
                harness.read(&format!("haskell-out/dx-haskell-gmp-{source}")),
                "pinned"
            );
        }
        let (refused, unserved) = gmp_sources("down changed");
        assert_refused(
            &unserved,
            "url served dx-haskell-gmp-source.tar.xz with its sha256",
        );
        let asset = refused
            .work()
            .join("haskell-out/dx-haskell-gmp-source.tar.xz");
        assert!(!asset.exists());
    }
}
