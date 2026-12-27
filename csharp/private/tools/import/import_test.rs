#[cfg(test)]
mod tests {
    use std::env;

    use dx_import::{AttributeValue, Imported, Request};
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::resolve_runfiles;

    const PROPS: &str = "Directory.Packages.props";

    fn import(files: &[(&str, &str)], asked: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("csharp-import-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let dotnet = resolve_runfiles(&env::var("DOTNET").unwrap());
        let request = Request {
            files: asked.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        };
        csharp_import::import(&dotnet, "net10.0", &request).map_err(|error| error.to_string())
    }

    fn sdk(framework: &str, body: &str) -> String {
        format!(
            "<Project Sdk=\"Microsoft.NET.Sdk\">\n<PropertyGroup><TreatWarningsAsErrors>true</TreatWarningsAsErrors>{framework}</PropertyGroup>\n<ItemGroup>\n{body}\n</ItemGroup>\n</Project>\n"
        )
    }

    fn packages(imported: &Imported) -> Vec<&str> {
        imported
            .manifest
            .lines()
            .map(str::trim)
            .filter(|line| line.contains(" Include="))
            .collect()
    }

    fn left(imported: &Imported) -> Vec<String> {
        imported
            .unmoved
            .iter()
            .map(|entry| format!("{}: {}", entry.file, entry.what))
            .collect()
    }

    const NET10: &str = "<TargetFramework>net10.0</TargetFramework>";

    #[test]
    fn project_files_move_with_the_versions_that_msbuild_sees() {
        let app = sdk(
            NET10,
            r#"<PackageReference Include="Serilog" Version="$(SerilogVersion)" />
<PackageReference Include="xunit" Version="[2.9.0]" />
<PackageReference Include="Ranged" Version="[1.2.0, 2.0.0)" />
<PackageReference Include="Floating" Version="3.*" />
<PackageReference Include="Unknown" Version="4.*" />
<PackageReference Include="Off" Version="1.0.0" Condition="'$(Never)' == 'yes'" />
<Reference Include="Old"><HintPath>..\lib\Old.dll</HintPath></Reference>"#,
        );
        let tests = sdk(
            NET10,
            r#"<PackageReference Include="serilog" Version="4.10.0" />
<PackageReference Include="Ranged" Version="1.*" />"#,
        );
        let library = sdk(NET10, r#"<Compile Include="A.fs" />"#);
        let imported = import(
            &[
                (
                    "Directory.Build.props",
                    "<Project><PropertyGroup><SerilogVersion>4.9.0</SerilogVersion></PropertyGroup></Project>\n",
                ),
                ("app/App.csproj", &app),
                (
                    "app/packages.lock.json",
                    r#"{"version":1,"dependencies":{"net10.0":{"Floating":{"type":"Direct","requested":"[3.*, )","resolved":"3.7.1"},"local":{"type":"Project"}}}}"#,
                ),
                ("lib/Lib.fsproj", &library),
                (
                    "nuget.config",
                    "<configuration>\n<packageSources>\n<add key=\"nuget\" value=\"https://api.nuget.org/v3/index.json\" />\n<add key=\"own\" value=\"https://user:secret@nuget.example.com/v3/index.json?key=secret\" />\n</packageSources>\n</configuration>\n",
                ),
                ("tests/Tests.csproj", &tests),
            ],
            &["app/App.csproj", "lib/Lib.fsproj", "tests/Tests.csproj"],
        )
        .unwrap();
        let (fsharp, named): (Vec<_>, Vec<_>) = packages(&imported)
            .into_iter()
            .partition(|line| line.contains("FSharp.Core"));
        assert_eq!(fsharp.len(), 1, "{}", imported.manifest);
        assert_eq!(
            named,
            [
                r#"<PackageVersion Include="Floating" Version="3.7.1" />"#,
                r#"<PackageVersion Include="Ranged" Version="1.2.0" />"#,
                r#"<PackageVersion Include="Serilog" Version="4.10.0" />"#,
                r#"<PackageVersion Include="xunit" Version="[2.9.0]" />"#,
                r#"<PackageVersion Include="xunit.runner.utility" Version="[2.9.0]" />"#,
            ]
        );
        assert_eq!(
            left(&imported),
            [
                "app/App.csproj: the local library ../lib/Old.dll",
                "app/App.csproj: the package Unknown, which has no single version but 4.*",
                "nuget.config: the package source own at https://nuget.example.com/v3/index.json",
                "tests/Tests.csproj: the package Ranged, which has no single version but 1.*",
                "app/App.csproj: Serilog 4.9.0",
            ]
        );
    }

    #[test]
    fn a_central_file_with_conditions_becomes_a_plain_one() {
        let central = r#"<Project>
<PropertyGroup><ManagePackageVersionsCentrally>true</ManagePackageVersionsCentrally></PropertyGroup>
<ItemGroup>
<PackageVersion Include="Both" Version="1.0.0" Condition="'$(TargetFramework)' == 'net8.0'" />
<PackageVersion Include="Both" Version="2.0.0" Condition="'$(TargetFramework)' == 'net10.0'" />
<PackageVersion Include="Unused" Version="5.0.0" />
<GlobalPackageReference Include="Analyzer" Version="7.0.0" />
</ItemGroup>
</Project>
"#;
        let app = sdk(
            "<TargetFrameworks>net8.0;net10.0</TargetFrameworks>",
            r#"<PackageReference Include="Both" />"#,
        );
        let imported = import(
            &[(PROPS, central), ("app/App.csproj", &app)],
            &[PROPS, "app/App.csproj"],
        )
        .unwrap();
        assert_eq!(
            imported.manifest,
            r#"<Project>
  <PropertyGroup>
    <ManagePackageVersionsCentrally>true</ManagePackageVersionsCentrally>
  </PropertyGroup>
  <ItemGroup>
    <GlobalPackageReference Include="Analyzer" Version="7.0.0" />
    <PackageVersion Include="Both" Version="2.0.0" />
    <PackageVersion Include="Unused" Version="5.0.0" />
  </ItemGroup>
</Project>
"#
        );
        assert_eq!(
            left(&imported),
            [
                "app/App.csproj: the target frameworks net8.0",
                "Directory.Packages.props: Both 1.0.0",
                "app/App.csproj: Both 1.0.0",
            ]
        );
    }

    #[test]
    fn old_formats_move_even_when_the_sdk_cannot_read_the_project() {
        let imported = import(
            &[
                (
                    "old/packages.config",
                    "<?xml version=\"1.0\"?>\n<packages>\n<package id=\"NUnit\" version=\"3.14.0\" targetFramework=\"net472\" />\n</packages>\n",
                ),
                (
                    "old/Old.csproj",
                    r#"<Project xmlns="http://schemas.microsoft.com/developer/msbuild/2003">
<PropertyGroup><TreatWarningsAsErrors>true</TreatWarningsAsErrors><TargetFrameworkVersion>v4.7.2</TargetFrameworkVersion></PropertyGroup>
<ItemGroup><Reference Include="nunit"><HintPath>..\packages\NUnit.3.14.0\lib\nunit.dll</HintPath></Reference></ItemGroup>
</Project>
"#,
                ),
                (
                    "web/packages.config",
                    "<packages><package id=\"jQuery\" version=\"3.7.1\" /></packages>\n",
                ),
                (
                    "web/Web.csproj",
                    "<Project><Import Project=\"missing.targets\" /></Project>\n",
                ),
                (
                    "paket.dependencies",
                    "source https://api.nuget.org/v3/index.json\nnuget FsCheck ~> 3.0\n",
                ),
                (
                    "paket.lock",
                    "NUGET\n  remote: https://api.nuget.org/v3/index.json\n    FsCheck (3.3.1)\n",
                ),
            ],
            &[
                "old/packages.config",
                "paket.dependencies",
                "web/packages.config",
            ],
        )
        .unwrap();
        assert_eq!(
            packages(&imported),
            [
                r#"<PackageVersion Include="FsCheck" Version="3.3.1" />"#,
                r#"<PackageVersion Include="NUnit" Version="3.14.0" />"#,
                r#"<PackageVersion Include="NUnitLite" Version="3.14.0" />"#,
                r#"<PackageVersion Include="jQuery" Version="3.7.1" />"#,
            ]
        );
        let notes = left(&imported);
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert_eq!(notes[0], "old/Old.csproj: the target frameworks net472");
        assert!(
            notes[1]
                .starts_with("web/Web.csproj: the project file, which the .NET SDK can't read: ")
                && notes[1].contains("missing.targets"),
            "{notes:?}"
        );
    }

    fn settings(imported: &Imported, folder: &str) -> Vec<String> {
        let found = imported.attributes.get(folder);
        found
            .into_iter()
            .flatten()
            .map(|attribute| match &attribute.value {
                AttributeValue::Flag(value) => format!("{} = {value}", attribute.name),
                AttributeValue::Names(names) => {
                    format!("{} = {}", attribute.name, names.join(" "))
                }
                AttributeValue::Text(text) => format!("{} = {text}", attribute.name),
            })
            .collect()
    }

    #[test]
    fn a_project_keeps_its_compiler_settings_for_the_framework_that_dx_locks() {
        let old = sdk(
            "<TargetFrameworks>net8.0;net10.0</TargetFrameworks><AssemblyName>App.Core</AssemblyName><LangVersion>9.0</LangVersion><AllowUnsafeBlocks>true</AllowUnsafeBlocks><DefineConstants Condition=\"'$(TargetFramework)' == 'net8.0'\">OLD</DefineConstants><DefineConstants Condition=\"'$(TargetFramework)' == 'net10.0'\">$(DefineConstants);NEW;NEW;SPAN</DefineConstants>",
            "",
        );
        let new = sdk(
            &format!("{NET10}<Nullable>enable</Nullable><LangVersion>latest</LangVersion>"),
            "",
        );
        let library = sdk(NET10, "");
        let imported = import(
            &[
                ("old/Old.csproj", &old),
                ("new/New.Name.csproj", &new),
                ("lib/Lib.fsproj", &library),
                ("two/One.csproj", &new),
                ("two/Two.csproj", &new),
            ],
            &[
                "old/Old.csproj",
                "new/New.Name.csproj",
                "lib/Lib.fsproj",
                "two/One.csproj",
            ],
        )
        .unwrap();
        assert_eq!(
            settings(&imported, "old"),
            [
                "out = App.Core",
                "allow_unsafe_blocks = true",
                "defines = NEW SPAN",
                "langversion = 9.0",
                "nullable = disable",
            ]
        );
        assert_eq!(settings(&imported, "new"), ["out = New.Name"]);
        assert_eq!(settings(&imported, "lib"), [""; 0]);
        assert_eq!(settings(&imported, "two"), [""; 0]);
        assert!(
            left(&imported)
                .iter()
                .any(|note| note.starts_with("two/Two.csproj: its compiler settings")),
            "{:?}",
            left(&imported)
        );
    }

    #[test]
    fn what_a_project_asks_of_the_sdk_is_listed_once_for_all_projects() {
        let app = r#"<Project Sdk="Microsoft.NET.Sdk">
<PropertyGroup><TargetFramework>net10.0</TargetFramework><ImplicitUsings>enable</ImplicitUsings></PropertyGroup>
<ItemGroup>
<Compile Remove="Skipped.cs" />
<Compile Include="../shared/Shared.cs" />
<EmbeddedResource Include="logo.png" />
<Using Include="System.Text" />
<None Update="data.json"><CopyToOutputDirectory>Always</CopyToOutputDirectory></None>
</ItemGroup>
</Project>
"#;
        let imported = import(
            &[("a/A.csproj", app), ("b/B.csproj", app)],
            &["a/A.csproj", "b/B.csproj"],
        )
        .unwrap();
        assert_eq!(
            left(&imported),
            [
                "<ImplicitUsings>",
                "<Using Include=\"System.Text\">",
                "compiler warnings, which fail the build here",
                "files that it copies beside the program",
                "the embedded files logo.png",
                "the files of <Compile Include=\"../shared/Shared.cs\">, which are in another folder",
                "the files that <Compile Remove=\"Skipped.cs\"> leaves out",
            ]
            .map(|what| format!("a/A.csproj: {what} (1 more project has the same)"))
        );
    }

    #[test]
    fn only_mstest_tests_need_an_entry_point_of_their_own() {
        for (package, want) in [
            (
                "MSTest",
                &["its MSTest tests, which need an entry point"][..],
            ),
            ("NUnit", &[]),
            ("xunit", &[]),
        ] {
            let project = sdk(
                NET10,
                &format!("<PackageReference Include=\"{package}\" Version=\"3.0.0\" />"),
            );
            for file in ["T.csproj", "T.fsproj"] {
                let imported = import(&[(file, &project)], &[file]).unwrap();
                let notes: Vec<String> =
                    want.iter().map(|note| format!("{file}: {note}")).collect();
                assert_eq!(left(&imported), notes, "{package}");
            }
        }
    }

    #[test]
    fn a_windows_project_keeps_its_platform() {
        let app = sdk(
            "<TargetFramework>net8.0-windows10.0.19041.0</TargetFramework><EnableWindowsTargeting>true</EnableWindowsTargeting>",
            r#"<PackageReference Include="A" Version="1.0.0" />"#,
        );
        let imported = import(&[("App.csproj", &app)], &["App.csproj"]).unwrap();
        assert!(
            imported
                .manifest
                .contains("<TargetFramework>net10.0-windows10.0.19041.0</TargetFramework>"),
            "{}",
            imported.manifest
        );
    }

    #[test]
    fn every_file_that_cannot_be_read_is_named_at_once() {
        let error = import(
            &[
                ("a/A.csproj", "<Project>"),
                ("b/packages.config", "<none />"),
                ("c/paket.dependencies", "nuget A\n"),
                (
                    "d/paket.dependencies",
                    "source https://api.nuget.org/v3/index.json\n",
                ),
            ],
            &[
                "a/A.csproj",
                "b/packages.config",
                "c/paket.dependencies",
                "d/paket.dependencies",
            ],
        )
        .unwrap_err();
        for (file, is_named) in [("a/A", true), ("b/p", true), ("c/p", true), ("d/p", false)] {
            assert_eq!(error.contains(file), is_named, "{error}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_that_names_it() {
        for (files, asked, reason) in [
            (
                &[(
                    "a/A.csproj",
                    "<Project><Import Project=\"missing.props\" /></Project>",
                )][..],
                "a/A.csproj",
                "missing.props",
            ),
            (&[("a/A.fsproj", "<Project>")], "a/A.fsproj", "Project"),
            (
                &[("a/packages.config", "<configuration />")],
                "a/packages.config",
                "the root element is not <packages>",
            ),
            (
                &[(
                    "a/packages.config",
                    "<packages>\n<package id=\"A\" />\n</packages>",
                )],
                "a/packages.config",
                "line 2: a package without an id and one version",
            ),
            (
                &[("a/paket.dependencies", "nuget A\n")],
                "a/paket.dependencies",
                "line 1: paket.lock has no version of A; run `paket install` first",
            ),
        ] {
            let error = import(files, &[asked]).unwrap_err();
            assert!(error.starts_with(&format!("{asked}: ")), "{error}");
            assert!(error.contains(reason), "{error}");
        }
    }
}
