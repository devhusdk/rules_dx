#[cfg(test)]
mod tests {
    use base64 as _;
    use csharp_lock::{
        Nuget, Tool, assemblies, lock_groups, manifest_frameworks, normalize_version, tools,
    };
    use dx_lock::{Download, Error, Outcome, Spec};
    use dx_lock_testing::{FixtureFetch, NoFetch};
    use serde_json as _;
    use std::fs;
    use std::path::Path;

    const ALPHA: &str =
        "https://api.nuget.org/v3-flatcontainer/alpha.core/1.2.0/alpha.core.1.2.0.nupkg";
    const BETA: &str = "https://api.nuget.org/v3-flatcontainer/beta/2.0.0/beta.2.0.0.nupkg";

    const MANIFEST: &str = "\
source https://api.nuget.org/v3/index.json
framework: net10.0
nuget Beta

group tools
source https://api.nuget.org/v3/index.json
framework: net10.0
nuget Alpha.Core
";

    const STATE: &str = "\
RESTRICTION: == net10.0
NUGET
  remote: https://api.nuget.org/v3/index.json
    Alpha.Core (1.2)
    Beta (2.0.0)
      Alpha.Core (>= 1.0)
      Gamma (>= 1.0) - restriction: < net20

GROUP tools
RESTRICTION: == net10.0
NUGET
  remote: https://api.nuget.org/v3/index.json
    Alpha.Core (1.2.0)
";

    struct Registry(FixtureFetch);

    impl Registry {
        fn new() -> Self {
            Self(FixtureFetch::new(&[(ALPHA, "ALPHA"), (BETA, "BETA")]))
        }
    }

    impl Download for Registry {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.0.bytes(url)
        }
    }

    fn set(manifest: &str, state: &str) -> dx_lock_testing::TempDir {
        dx_lock_testing::dir_with(&[("paket.dependencies", manifest), ("paket.lock", state)])
    }

    fn lock(dir: &Path, registry: &Registry) -> Result<Outcome, Error> {
        let hub = dx_families::hub("nuget").expect("nuget is registered");
        let spec = Spec::from(hub);
        dx_lock_testing::lock(&spec, dir, &Nuget::new(&spec, registry), &NoFetch)
    }

    #[test]
    fn registry_fixtures_write_the_golden_lock() {
        let dir = set(MANIFEST, STATE);
        assert_eq!(lock(dir.path(), &Registry::new()), Ok(Outcome::Written));
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &dir.path().join("nuget.lock.json"),
            "csharp/private/tools/lock/testdata/golden.lock.json",
        );
        let state = fs::read_to_string(dir.path().join("paket.lock")).expect("state");
        assert_eq!(state, STATE);
    }

    #[test]
    fn unchanged_packages_are_kept_without_a_download() {
        let dir = set(MANIFEST, STATE);
        assert_eq!(lock(dir.path(), &Registry::new()), Ok(Outcome::Written));
        fs::write(
            dir.path().join("paket.dependencies"),
            format!("{MANIFEST}\n"),
        )
        .expect("manifest");
        let registry = Registry::new();
        assert_eq!(lock(dir.path(), &registry), Ok(Outcome::Written));
        assert_eq!(registry.0.asked(), Vec::<String>::new());
    }

    #[test]
    fn a_group_missing_from_the_state_fails() {
        let dir = set(&format!("{MANIFEST}\ngroup docs\nnuget Beta\n"), STATE);
        let error = lock(dir.path(), &Registry::new()).expect_err("refused");
        assert_eq!(error.to_string(), "paket.lock has no group docs");
    }

    #[test]
    fn a_manifest_that_cannot_be_locked_says_why() {
        for (manifest, want) in [
            (
                "source https://example.com/v3/index.json\nnuget Beta\n",
                "source https://example.com/v3/index.json is not https://api.nuget.org/v3/index.json",
            ),
            (
                "group tools\nnuget Beta\ngroup Tools\n",
                "group Tools is named twice",
            ),
            (
                "github owner/repo\n",
                "a `github` dependency has no NuGet archive",
            ),
            (
                "group tools\n  git https://example.com/repo\n",
                "a `git` dependency has no NuGet archive",
            ),
            (
                "clitool dotnet-tool\n",
                "a `clitool` dependency has no NuGet archive",
            ),
        ] {
            let dir = set(manifest, STATE);
            let error = lock(dir.path(), &Registry::new()).expect_err(manifest);
            assert_eq!(error.to_string(), format!("paket.dependencies: {want}"));
        }
    }

    #[test]
    fn a_state_that_cannot_be_read_names_the_line() {
        for (state, want) in [
            (
                "GITHUB\n  remote: owner/repo\n",
                "a GITHUB section has no NuGet archive on line 1",
            ),
            (
                "NUGET\n  remote: https://example.com/v3/index.json\n",
                "remote https://example.com/v3/index.json is not https://api.nuget.org/v3/index.json on line 2",
            ),
            (
                "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    Beta 2.0.0\n",
                "cannot read the line \"Beta 2.0.0\" on line 3",
            ),
            (
                "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    Beta (2.0.0)\n    beta (2.0.1)\n",
                "a second entry for beta on line 4",
            ),
        ] {
            let error = lock_groups(state).expect_err(state);
            assert_eq!(error.to_string(), want);
        }
    }

    #[test]
    fn a_dependency_goes_to_the_package_above_it_in_its_own_group() {
        let groups = lock_groups(STATE).expect("groups");
        let summary: Vec<(&str, &str, &str, &[String])> = groups
            .iter()
            .flat_map(|(group, packages)| {
                packages.iter().map(|package| {
                    (
                        group.as_str(),
                        package.name.as_str(),
                        package.version.as_str(),
                        package.deps.as_slice(),
                    )
                })
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("main", "Alpha.Core", "1.2.0", &[][..]),
                (
                    "main",
                    "Beta",
                    "2.0.0",
                    &["Alpha.Core".to_owned(), "Gamma".to_owned()][..]
                ),
                ("tools", "Alpha.Core", "1.2.0", &[][..]),
            ]
        );
    }

    #[test]
    fn versions_take_the_nuget_normal_form() {
        assert_eq!(normalize_version("1.62"), "1.62.0");
        assert_eq!(normalize_version("4.6.1"), "4.6.1");
        assert_eq!(normalize_version("1.2.3.0"), "1.2.3");
        assert_eq!(normalize_version("1.2.3.4"), "1.2.3.4");
        assert_eq!(normalize_version("01.002.0-beta.1+sha"), "1.2.0-beta.1");
    }

    #[test]
    fn each_group_takes_its_framework_restriction() {
        let frameworks = manifest_frameworks(
            "framework: net10.0, >= net8.0,net10.0\n\ngroup tools\n  framework: net9.0\n\ngroup docs\n  nuget Beta\n",
        );
        assert_eq!(
            frameworks.into_iter().collect::<Vec<_>>(),
            [
                (
                    "main".to_owned(),
                    vec!["net10.0".to_owned(), "net8.0".to_owned()]
                ),
                ("tools".to_owned(), vec!["net9.0".to_owned()]),
            ]
        );
    }

    #[test]
    fn a_group_without_a_framework_fails() {
        let dir = set(
            "source https://api.nuget.org/v3/index.json\nnuget Beta\n",
            STATE,
        );
        let error = lock(dir.path(), &Registry::new()).expect_err("refused");
        assert_eq!(
            error.to_string(),
            "paket.dependencies: group main has no framework restriction"
        );
    }

    fn archive(files: &[(&str, &str)]) -> Vec<u8> {
        let mut writer = dx_archive_testing::RawZip::new();
        for &(name, text) in files {
            writer.add_file(name, text.as_bytes()).expect("entry");
        }
        writer.finish().expect("archive")
    }

    #[test]
    fn tool_packages_name_their_commands_per_framework() {
        let bytes = archive(&[
            (
                "Tool.nuspec",
                "<package><metadata><packageTypes><packageType name=\"DotnetTool\" /></packageTypes></metadata></package>",
            ),
            (
                "tools/net10.0/any/DotnetToolSettings.xml",
                "<DotNetCliTool Version=\"1\"><Commands><Command Name=\"tool\" EntryPoint=\"Tool.dll\" Runner=\"dotnet\" /></Commands></DotNetCliTool>",
            ),
        ]);
        let found = tools(&bytes).expect("tools");
        assert_eq!(
            found.get("net10.0").map(Vec::as_slice),
            Some(
                [Tool {
                    entrypoint: "Tool.dll".to_owned(),
                    name: "tool".to_owned(),
                    runner: "dotnet".to_owned(),
                }]
                .as_slice()
            )
        );
    }

    #[test]
    fn a_tool_command_without_a_field_says_which() {
        for (command, want) in [
            ("EntryPoint=\"Tool.dll\" Runner=\"dotnet\"", "Name"),
            ("Name=\"tool\" Runner=\"dotnet\"", "EntryPoint"),
            ("Name='tool' EntryPoint='Tool.dll'", "Runner"),
        ] {
            let bytes = archive(&[
                ("Tool.nuspec", "<packageType name=\"DotnetTool\" />"),
                (
                    "tools/net10.0/any/DotnetToolSettings.xml",
                    &format!("<Commands><Command {command} /></Commands>"),
                ),
            ]);
            let error = tools(&bytes).expect_err(want);
            assert_eq!(
                error.to_string(),
                format!("tools/net10.0/any/DotnetToolSettings.xml: a Command without {want}")
            );
        }
    }

    #[test]
    fn a_package_provides_the_assemblies_of_every_framework_once() {
        let bytes = archive(&[
            ("lib/net8.0/Zeta.dll", ""),
            ("lib/net10.0/Zeta.dll", ""),
            ("lib/net10.0/Alpha.Core.DLL", ""),
            ("lib/net10.0/Alpha.Core.xml", ""),
            ("ref/net10.0/Reference.dll", ""),
            ("tools/net10.0/any/Tool.dll", ""),
        ]);
        assert_eq!(
            assemblies(&bytes).expect("assemblies"),
            ["Alpha.Core", "Zeta"]
        );
    }

    #[test]
    fn library_packages_have_no_commands() {
        let bytes = archive(&[
            ("Lib.nuspec", "<package><metadata /></package>"),
            ("tools/net10.0/any/DotnetToolSettings.xml", "<Commands />"),
        ]);
        assert!(tools(&bytes).expect("tools").is_empty());
    }

    #[test]
    fn unsafe_package_members_are_refused() {
        let bytes = archive(&[("../Tool.nuspec", "<package />")]);
        let dot_dot = r#"archive member name "../Tool.nuspec" must not contain '.' or '..'"#;
        let tools_error = tools(&bytes).expect_err("dot dot");
        assert_eq!(tools_error.to_string(), dot_dot);
        let assemblies_error = assemblies(&bytes).expect_err("dot dot");
        assert_eq!(assemblies_error.to_string(), dot_dot);
        let oversized = "x".repeat(9 << 20);
        let big = archive(&[("Tool.nuspec", oversized.as_str())]);
        let size_error = tools(&big).expect_err("oversized");
        assert_eq!(
            size_error.to_string(),
            r#"Tool.nuspec: archive member "Tool.nuspec" exceeds the read size cap"#
        );
    }
}
