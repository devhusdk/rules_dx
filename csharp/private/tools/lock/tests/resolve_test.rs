#[cfg(test)]
mod tests {
    use csharp_lock::{Nuget, import_names};
    use dx_lock::{Error, Lock, Outcome, Spec};
    use dx_lock_testing::{NoFetch, TempDir};
    use std::fs;

    const LOCK: &str = "nuget.lock.json";

    const MANIFEST: &str = "Directory.Packages.props";

    fn archive<Content: AsRef<[u8]>>(files: &[(&str, Content)]) -> Vec<u8> {
        let mut writer = dx_archive_testing::RawZip::new();
        for (name, content) in files {
            writer.add_file(name, content.as_ref()).expect("entry");
        }
        writer.finish().expect("archive")
    }

    fn feed() -> TempDir {
        let feed = dx_test_scratch::tempdir("dx-nuget-feed-");
        let framework = |name: &str, deps: &[(&str, &str)]| {
            let listed = deps
                .iter()
                .map(|&(id, version)| format!("<dependency id=\"{id}\" version=\"{version}\" />"))
                .collect::<Vec<_>>()
                .concat();
            format!("<group targetFramework=\"{name}\">{listed}</group>")
        };
        let library = "<dependencies />".to_owned();
        for (id, version, metadata, file) in [
            ("Alpha.Core", "1.0.0", &library, "lib/net8.0/Alpha.Core.dll"),
            ("Alpha.Core", "1.2.0", &library, "lib/net8.0/Alpha.Core.dll"),
            (
                "Beta",
                "2.0.0",
                &format!(
                    "<dependencies>{}{}</dependencies>",
                    framework("net8.0", &[("alpha.core", "1.0.0")]),
                    framework("net10.0", &[("alpha.core", "1.2.0")]),
                ),
                "lib/net8.0/Beta.dll",
            ),
            (
                "Gamma.Tool",
                "3.0.0-rc.1",
                &"<packageTypes><packageType name=\"DotnetTool\" /></packageTypes>".to_owned(),
                "tools/net10.0/any/gamma.dll",
            ),
            (
                "Delta.App.Ref",
                "5.0.0",
                &"<packageTypes><packageType name=\"DotnetPlatform\" /></packageTypes>".to_owned(),
                "ref/net5.0/Delta.dll",
            ),
        ] {
            let nuspec = format!(
                "\u{feff}<package xmlns=\"http://schemas.microsoft.com/packaging/2013/05/nuspec.xsd\"><metadata><id>{id}</id><version>{version}</version><authors>dx</authors><description>{id}</description>{metadata}</metadata></package>"
            );
            let bytes = archive(&[(&format!("{id}.nuspec"), nuspec.as_str()), (file, id)]);
            fs::write(feed.path().join(format!("{id}.{version}.nupkg")), bytes).expect("package");
        }
        feed
    }

    fn props(frameworks: &str, packages: &[(&str, &str)]) -> String {
        let listed = packages
            .iter()
            .map(|&(id, version)| {
                format!("    <PackageVersion Include=\"{id}\" Version=\"{version}\" />\n")
            })
            .collect::<Vec<_>>()
            .concat();
        format!(
            "<Project>\n  <PropertyGroup>\n    <ManagePackageVersionsCentrally>true</ManagePackageVersionsCentrally>\n{frameworks}  </PropertyGroup>\n  <ItemGroup>\n{listed}  </ItemGroup>\n</Project>\n"
        )
    }

    fn lock(manifest: &str) -> Result<TempDir, Error> {
        let feed = feed();
        let dir = dx_lock_testing::dir_with(&[
            (MANIFEST, manifest),
            ("dotnet/target_framework", "net10.0\n"),
        ]);
        let spec = Spec::from(dx_families::hub("nuget").expect("nuget is registered"));
        let nuget = Nuget::new(
            &spec,
            dx_testing::env_file("DOTNET"),
            dir.path().join("dotnet/target_framework"),
            &feed.path().to_string_lossy(),
        );
        let outcome = dx_lock_testing::lock(&spec, dir.path(), &nuget, &NoFetch)?;
        assert_eq!(outcome, Outcome::Written);
        Ok(dir)
    }

    fn versions(dir: &TempDir) -> Vec<(String, String)> {
        let text = fs::read_to_string(dir.path().join(LOCK)).expect("lock");
        Lock::from_json(&text)
            .expect("a valid lock")
            .packages
            .into_iter()
            .map(|package| (package.name, package.version))
            .collect()
    }

    #[test]
    fn a_library_with_dependencies_and_a_tool_write_the_golden_lock() {
        let dir = lock(&props("", &[("beta", "2.0"), ("Gamma.Tool", "3.0.0-rc.1")]))
            .expect("the packages resolve");
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &dir.path().join(LOCK),
            "csharp/private/tools/lock/testdata/golden.lock.json",
        );
    }

    #[test]
    fn each_package_gets_one_version_that_fits_every_framework() {
        for (frameworks, packages, want) in [
            (
                "<TargetFramework>net8.0</TargetFramework>",
                &[("Beta", "2.0.0")][..],
                &[("Alpha.Core", "1.0.0"), ("Beta", "2.0.0")][..],
            ),
            (
                "<TargetFrameworks>net8.0;net10.0</TargetFrameworks>",
                &[("Beta", "2.0.0")][..],
                &[("Alpha.Core", "1.2.0"), ("Beta", "2.0.0")][..],
            ),
            ("", &[][..], &[][..]),
            (
                "",
                &[("Gamma.Tool", "[3.0.0-rc.1]")][..],
                &[("Gamma.Tool", "3.0.0-rc.1")][..],
            ),
            (
                "",
                &[("Delta.App.Ref", "[5.0.0]")][..],
                &[("Delta.App.Ref", "5.0.0")][..],
            ),
            (
                "",
                &[("Beta", "2.0.0"), ("Delta.App.Ref", "[5.0.0]")][..],
                &[
                    ("Alpha.Core", "1.2.0"),
                    ("Beta", "2.0.0"),
                    ("Delta.App.Ref", "5.0.0"),
                ][..],
            ),
        ] {
            let dir = lock(&props(frameworks, packages)).expect(frameworks);
            let wanted: Vec<_> = want
                .iter()
                .map(|&(name, version)| (name.to_owned(), version.to_owned()))
                .collect();
            assert_eq!(versions(&dir), wanted, "{frameworks} {packages:?}");
        }
    }

    #[test]
    fn a_set_nuget_cannot_resolve_says_only_why() {
        for (packages, code) in [
            (&[("Missing", "1.0.0")][..], "NU1101: "),
            (&[("Beta", "9.0.0")][..], "NU1102: "),
            (
                &[("Beta", "2.0.0"), ("Alpha.Core", "1.0.0")][..],
                "NU1605: ",
            ),
            (
                &[("Beta", "2.0.0"), ("Alpha.Core", "[1.0.0]")][..],
                "NU1605: ",
            ),
        ] {
            let error = lock(&props("", packages)).expect_err(code);
            let why = error.to_string();
            assert!(why.starts_with(code), "{why}");
            assert_eq!(
                why.ends_with("raise each package named above there to the version that needs it"),
                code == "NU1605: ",
                "{why}"
            );
        }
    }

    #[test]
    fn a_manifest_that_cannot_be_read_names_the_file_and_line() {
        let error = lock(&props("", &[("Beta", "2.*")])).expect_err("a floating version");
        assert_eq!(
            error.to_string(),
            "Directory.Packages.props: Beta asks for \"2.*\", not for one version; write a version such as 1.2.3, which dx update raises, on line 6"
        );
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
            ("fable//Alpha.fsproj", ""),
        ]);
        assert_eq!(
            import_names(&bytes).expect("import names"),
            ["Alpha.Core", "Zeta"]
        );
    }

    #[test]
    fn a_package_provides_the_namespaces_of_its_public_types() {
        let content = fs::read(dx_testing::env_file("ASSEMBLY")).expect("the assembly");
        let bytes = archive(&[("lib/net10.0/Package.dll", &content)]);
        assert_eq!(
            import_names(&bytes).expect("import names"),
            ["Host.Extensions", "Package", "Package.Model"]
        );
        let error = import_names(&archive(&[(
            "lib/net10.0/Cut.dll",
            content.split_at(content.len() / 8).0,
        )]))
        .expect_err("a cut assembly");
        assert_eq!(
            error.to_string(),
            "lib/net10.0/Cut.dll is not an assembly .NET can read"
        );
    }

    #[test]
    fn unsafe_package_members_are_refused() {
        let error = import_names(&archive(&[("../Tool.dll", "")])).expect_err("dot dot");
        assert_eq!(
            error.to_string(),
            r#"archive member name "../Tool.dll" must not contain '.' or '..'"#
        );
    }
}
