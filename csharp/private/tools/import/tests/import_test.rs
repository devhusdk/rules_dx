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
<PackageReference Include="Empty" Version="[$(Unset)]" />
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
                "app/App.csproj: the package Off, which MSBuild leaves out on this machine",
                "app/App.csproj: the package Unknown, which has no single version but 4.*",
                "app/App.csproj: the package Empty, which has no version",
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
    fn a_plain_central_file_keeps_its_text_and_gains_only_what_it_lacks() {
        let central = "<Project>\n  <!-- ours -->\n  <ItemGroup>\n    <PackageVersion Include=\"xunit\" Version=\"2.9.3\" />\n  </ItemGroup>\n</Project>\n";
        let tests = sdk(NET10, r#"<PackageReference Include="xunit" />"#);
        let imported = import(
            &[(PROPS, central), ("tests/Tests.csproj", &tests)],
            &[PROPS, "tests/Tests.csproj"],
        )
        .unwrap();
        assert_eq!(
            imported.manifest,
            central.replace(
                "Version=\"2.9.3\" />\n",
                "Version=\"2.9.3\" />\n    <PackageVersion Include=\"xunit.runner.utility\" Version=\"2.9.3\" />\n"
            )
        );
    }

    #[test]
    fn a_higher_version_override_raises_the_central_version() {
        let central = "<Project>\n  <ItemGroup>\n    <PackageVersion Include=\"xunit\" Version=\"2.9.3\" />\n    <PackageVersion Include=\"Serilog\" Version=\"4.3.0\" />\n  </ItemGroup>\n</Project>\n";
        let tests = sdk(
            NET10,
            r#"<PackageReference Include="Serilog" VersionOverride="4.0.0" />
<PackageReference Include="xunit" VersionOverride="2.10.0" />"#,
        );
        let imported = import(
            &[(PROPS, central), ("tests/Tests.csproj", &tests)],
            &[PROPS, "tests/Tests.csproj"],
        )
        .unwrap();
        let raised = central.replace("2.9.3", "2.10.0");
        assert!(
            imported.manifest.starts_with(
                raised
                    .split_once("  </ItemGroup>")
                    .expect("the item group")
                    .0
            ),
            "{}",
            imported.manifest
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

    #[test]
    fn a_packages_config_beside_an_sdk_project_is_not_read() {
        let config = r#"<packages><package id="Moq" version="4.0.0" /></packages>"#;
        let tests = sdk(
            NET10,
            r#"<PackageReference Include="Serilog" Version="4.10.0" />
<Reference Include="Old"><HintPath>..\packages\Old.1.0.0\lib\Old.dll</HintPath></Reference>"#,
        );
        let imported = import(
            &[
                ("tests/Tests.csproj", &tests),
                ("tests/packages.config", config),
            ],
            &["tests/Tests.csproj", "tests/packages.config"],
        )
        .unwrap();
        assert_eq!(
            packages(&imported),
            [r#"<PackageVersion Include="Serilog" Version="4.10.0" />"#]
        );
        assert_eq!(
            left(&imported),
            [
                "tests/Tests.csproj: the local library ../packages/Old.1.0.0/lib/Old.dll",
                "tests/packages.config: its packages, which .NET ignores because the project beside it uses PackageReference",
            ]
        );
    }

    #[test]
    fn a_packages_config_with_no_project_beside_it_is_not_read() {
        let app = sdk(
            NET10,
            r#"<PackageReference Include="Tool" Version="1.0.0" />"#,
        );
        let imported = import(
            &[
                ("app/App.csproj", &app),
                (
                    "docs/tools/packages.config",
                    r#"<packages><package id="Tool" version="0.9.0" /></packages>"#,
                ),
            ],
            &["app/App.csproj", "docs/tools/packages.config"],
        )
        .unwrap();
        assert_eq!(
            packages(&imported),
            [r#"<PackageVersion Include="Tool" Version="1.0.0" />"#]
        );
        assert_eq!(
            left(&imported),
            ["docs/tools/packages.config: its packages, which no project beside it builds with"]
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
                AttributeValue::Dict(entries) => format!("{} = {entries:?}", attribute.name),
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
        let library = sdk(
            &format!(
                "{NET10}<LangVersion>9.0</LangVersion><AllowUnsafeBlocks>true</AllowUnsafeBlocks><DefineConstants>FS</DefineConstants><ImplicitUsings>enable</ImplicitUsings>"
            ),
            "",
        );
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
        assert_eq!(
            settings(&imported, "lib"),
            ["out = Lib", "defines = FS", "langversion = 9.0"]
        );
        assert!(imported.extra.is_empty(), "{:?}", imported.extra);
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
    fn a_project_keeps_the_warnings_it_turns_off() {
        for (name, properties, want) in [
            ("a/A.csproj", "", &["out = A"][..]),
            (
                "a/A.csproj",
                "<NoWarn>$(NoWarn);0168;CA1822;NU1603</NoWarn>",
                &["out = A", "nowarn = CA1822 CS0168 CS1701 CS1702"][..],
            ),
            (
                "a/A.fsproj",
                "<NoWarn>$(NoWarn);FS3513;57</NoWarn><WarningsNotAsErrors>$(WarningsNotAsErrors);44</WarningsNotAsErrors>",
                &[
                    "out = A",
                    "nowarn = FS3513 FS57",
                    "warnings_not_as_errors = FS44",
                ][..],
            ),
        ] {
            let body = format!("{NET10}<Nullable>enable</Nullable>{properties}");
            let imported = import(&[(name, &sdk(&body, ""))], &[name]).unwrap();
            assert_eq!(settings(&imported, "a"), want, "{name} {properties}");
        }
    }

    #[test]
    fn a_project_that_writes_a_documentation_file_keeps_it() {
        let asked = "generate_documentation_file = true";
        for (name, properties, want) in [
            ("a/A.csproj", "", &["out = A"][..]),
            (
                "a/A.csproj",
                "<GenerateDocumentationFile>true</GenerateDocumentationFile>",
                &["out = A", asked][..],
            ),
            (
                "a/A.csproj",
                "<DocumentationFile>docs/A.xml</DocumentationFile>",
                &["out = A", asked][..],
            ),
            (
                "a/A.csproj",
                "<GenerateDocumentationFile>false</GenerateDocumentationFile><DocumentationFile>docs/A.xml</DocumentationFile>",
                &["out = A"][..],
            ),
            (
                "a/A.fsproj",
                "<GenerateDocumentationFile>true</GenerateDocumentationFile>",
                &["out = A"][..],
            ),
        ] {
            let imported = import(&[(name, &app(properties, ""))], &[name]).unwrap();
            assert_eq!(settings(&imported, "a"), want, "{name} {properties}");
        }
    }

    #[test]
    fn a_strong_named_project_is_signed_with_its_key_file() {
        let signed = |key: &str, more: &str| {
            app(
                &format!(
                    "<SignAssembly>true</SignAssembly><AssemblyOriginatorKeyFile>{key}</AssemblyOriginatorKeyFile>{more}"
                ),
                "",
            )
        };
        let shared = signed("..\\keys\\all.snk", "");
        let own = signed("$(MSBuildProjectDirectory)/own.snk", "");
        let delayed = signed("own.snk", "<DelaySign>true</DelaySign>");
        let gone = signed("../../outside.snk", "");
        let imported = import(
            &[
                ("keys/all.snk", "key"),
                ("shared/A.csproj", &shared),
                ("own/B.csproj", &own),
                ("own/own.snk", "key"),
                ("delayed/C.csproj", &delayed),
                ("delayed/own.snk", "key"),
                ("gone/D.csproj", &gone),
            ],
            &[
                "shared/A.csproj",
                "own/B.csproj",
                "delayed/C.csproj",
                "gone/D.csproj",
            ],
        )
        .unwrap();
        for (folder, key) in [("shared", "keys/all.snk"), ("own", "own/own.snk")] {
            assert_eq!(
                settings(&imported, folder).last(),
                Some(&format!("keyfile = {key}"))
            );
        }
        assert_eq!(
            left(&imported),
            [
                "delayed/C.csproj: public signing or delayed signing",
                "gone/D.csproj: a strong-name key file that is not in the workspace",
            ]
        );
    }

    #[test]
    fn the_friend_assemblies_of_a_library_see_its_internals() {
        let items = r#"<InternalsVisibleTo Include="B.Tests" /><InternalsVisibleTo Include="A.Tests, PublicKey=00" /><AssemblyAttribute Include="System.Runtime.CompilerServices.InternalsVisibleToAttribute"><_Parameter1>C.Tests, PublicKey=00</_Parameter1></AssemblyAttribute><AssemblyAttribute Include="System.CLSCompliantAttribute"><_Parameter1>true</_Parameter1></AssemblyAttribute>"#;
        let imported = import(&[("a/A.fsproj", &app("", items))], &["a/A.fsproj"]).unwrap();
        assert_eq!(
            settings(&imported, "a"),
            ["out = A", "internals_visible_to = A.Tests B.Tests C.Tests"]
        );
    }

    #[test]
    fn what_a_project_asks_of_the_sdk_is_listed_once_for_all_projects() {
        let app = r#"<Project Sdk="Microsoft.NET.Sdk">
<PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup>
<ItemGroup>
<Compile Remove="Skipped.cs" />
<Compile Include="../shared/*.cs" />
<Compile Include="../shared/Linked.cs" />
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
                "compiler warnings, which fail the build here",
                "the files of <Compile Include=\"../shared/*.cs\">, which are in another folder",
            ]
            .map(|what| format!("a/A.csproj: {what} (1 more project has the same)"))
        );
    }

    #[test]
    fn files_that_a_project_removes_from_compile_are_left_out_of_its_targets() {
        let project = app(
            "",
            r#"<Compile Remove="Only/*.cs" Condition="'$(Target)' != 'other'" />
<Compile Remove="Skipped.cs" />
<Compile Remove="Nested/**" />"#,
        );
        let source = "class C {}\n";
        let files = [
            ("a/A.csproj", project.as_str()),
            ("a/Kept.cs", source),
            ("a/Skipped.cs", source),
            ("a/Only/One.cs", source),
            ("a/obj/Made.cs", source),
            ("a/Nested/Nested.csproj", "<Project />\n"),
            ("a/Nested/Own.cs", source),
        ];
        let imported = import(&files, &["a/A.csproj"]).unwrap();
        assert_eq!(
            imported.extra.get("a/BUILD.bazel").map(String::as_str),
            Some("# gazelle:exclude Only/One.cs\n# gazelle:exclude Skipped.cs\n")
        );

        let mut written = files.to_vec();
        written.push(("a/BUILD.bazel", "# gazelle:exclude Skipped.cs\n"));
        let again = import(&written, &["a/A.csproj"]).unwrap();
        assert_eq!(again.extra.get("a/BUILD.bazel"), None);
        assert_eq!(
            left(&again),
            [
                "a/BUILD.bazel: `# gazelle:exclude Only/One.cs`, for files that the project does not compile"
            ]
        );
    }

    fn app(properties: &str, items: &str) -> String {
        sdk(
            &format!("{NET10}<Nullable>enable</Nullable>{properties}"),
            items,
        )
    }

    #[test]
    fn files_that_a_project_copies_or_embeds_go_to_its_target() {
        let same = app(
            "",
            r#"<None Remove="data/*.json" /><None Include="data/*.json"><CopyToOutputDirectory>Always</CopyToOutputDirectory></None>
<None Update="never.txt"><CopyToOutputDirectory>Never</CopyToOutputDirectory></None>
<Content Include="page.html" CopyToOutputDirectory="PreserveNewest" />
<None Include="renamed.txt" Link="other.txt" CopyToOutputDirectory="Always" />
<None Include="../shared/a.txt" CopyToOutputDirectory="Always" />
<None Include="gone.txt" CopyToOutputDirectory="Always" />
<EmbeddedResource Include="img/logo.png;my-img/logo.png;text.da.txt" />
<EmbeddedResource Include="named.txt" LogicalName="Named" />"#,
        );
        let other = app(
            "<RootNamespace>Other</RootNamespace>",
            r#"<EmbeddedResource Include="logo.png" />"#,
        );
        let mut files = vec![
            ("a/A.csproj", same.as_str()),
            ("b/B.fsproj", same.as_str()),
            ("c/C.csproj", other.as_str()),
            ("c/T.resx", "<root />"),
            ("c/logo.png", ""),
            ("shared/a.txt", ""),
        ];
        let own: Vec<String> = ["a", "b"]
            .iter()
            .flat_map(|dir| {
                [
                    "data/one.json",
                    "data/two.json",
                    "never.txt",
                    "page.html",
                    "renamed.txt",
                    "img/logo.png",
                    "my-img/logo.png",
                    "text.da.txt",
                    "named.txt",
                ]
                .map(|name| format!("{dir}/{name}"))
            })
            .collect();
        files.extend(own.iter().map(|file| (file.as_str(), "")));
        let imported = import(&files, &["a/A.csproj", "b/B.fsproj", "c/C.csproj"]).unwrap();
        for (dir, name) in [("a", "A"), ("b", "B")] {
            assert_eq!(
                settings(&imported, dir),
                [
                    &format!("out = {name}"),
                    "content_files = data/one.json data/two.json page.html",
                    "resources = img/logo.png",
                ]
            );
        }
        assert_eq!(
            settings(&imported, "c"),
            ["out = C", "root_namespace = Other", "resources = T.resx"]
        );
        assert_eq!(
            left(&imported),
            [
                "a/A.csproj: the embedded files my-img/logo.png, text.da.txt, named.txt (1 more project has the same)",
                "a/A.csproj: the files renamed.txt, ../shared/a.txt, gone.txt, which it copies beside the program from another folder or under another name (1 more project has the same)",
                "c/C.csproj: the embedded files logo.png",
            ]
        );
    }

    #[test]
    fn usings_of_the_project_file_move_to_a_source_file() {
        let usings = app(
            "<ImplicitUsings>enable</ImplicitUsings>",
            r#"<Using Include="Zed" /><Using Include="Acme.Text" Alias="Text" />
<Using Include="System.Math" Static="true" /><Using Remove="System.Net.Http" />"#,
        );
        let own = app("", r#"<Using Include="Own" />"#);
        let imported = import(
            &[
                ("a/A.csproj", &usings),
                ("b/B.csproj", &own),
                ("b/GlobalUsings.cs", "global using Other;\n"),
                ("c/C.csproj", &own),
                ("c/GlobalUsings.cs", "global using Own;\n"),
                ("d/D.csproj", &app("", "")),
            ],
            &["a/A.csproj", "b/B.csproj", "c/C.csproj", "d/D.csproj"],
        )
        .unwrap();
        let written: Vec<(&str, &str)> = imported
            .extra
            .iter()
            .map(|(file, text)| (file.as_str(), text.as_str()))
            .collect();
        assert_eq!(
            written,
            [
                (
                    "a/GlobalUsings.cs",
                    "// <auto-generated/>\nglobal using System;\nglobal using System.Collections.Generic;\nglobal using System.IO;\nglobal using System.Linq;\nglobal using System.Threading;\nglobal using System.Threading.Tasks;\nglobal using Zed;\nglobal using static System.Math;\nglobal using Text = Acme.Text;\n"
                ),
                (
                    "b/ImplicitUsings.cs",
                    "// <auto-generated/>\nglobal using Own;\n"
                ),
            ]
        );
        assert!(left(&imported).is_empty(), "{:?}", left(&imported));
    }

    #[test]
    fn usings_with_no_free_file_name_are_named_for_a_person_to_add() {
        let own = app("", r#"<Using Include="Own" /><Using Include="Other" />"#);
        let imported = import(
            &[
                ("a/A.csproj", &own),
                ("a/GlobalUsings.cs", "global using Other;\n"),
                ("a/ImplicitUsings.cs", "global using Third;\n"),
            ],
            &["a/A.csproj"],
        )
        .unwrap();
        assert!(imported.extra.is_empty(), "{:?}", imported.extra);
        assert_eq!(
            left(&imported),
            ["a/GlobalUsings.cs: `global using Own;`, which the project file adds"]
        );
    }

    #[test]
    fn a_project_with_two_test_frameworks_runs_the_one_of_the_locked_framework() {
        let nunit = r#"<PackageReference Include="NUnit" Version="4.0.0" />"#;
        let old = r#"<PackageReference Include="xunit" Version="2.9.0" Condition="'$(TargetFramework)' != 'net10.0'" />"#;
        let new = r#"<PackageReference Include="xunit.v3" Version="3.0.0" />"#;
        for (body, runner) in [
            (format!("{nunit}{old}"), Some("runner = nunit")),
            (
                format!(
                    "{new}{}",
                    nunit.replace("/>", "Condition=\"'$(TargetFramework)' == 'net8.0'\" />")
                ),
                Some("runner = xunit"),
            ),
            (format!("{nunit}{new}"), None),
            (nunit.to_owned(), None),
        ] {
            let project = sdk(
                "<TargetFrameworks>net8.0;net10.0</TargetFrameworks><Nullable>enable</Nullable>",
                &body,
            );
            let imported = import(&[("T.csproj", &project)], &["T.csproj"]).unwrap();
            let want: Vec<&str> = core::iter::once("out = T").chain(runner).collect();
            assert_eq!(settings(&imported, ""), want, "{body}");
        }
    }

    #[test]
    fn a_project_for_older_frameworks_is_built_for_one_the_locked_sdk_can_stand_in_for() {
        let conditional = "<PropertyGroup Condition=\"'$(TargetFramework)' == 'net461'\"><DefineConstants>$(DefineConstants);OLD</DefineConstants></PropertyGroup>";
        for (frameworks, want) in [
            (
                "netstandard2.0;net40;netstandard2.1",
                &["target_frameworks = netstandard2.1", "out = T"][..],
            ),
            ("net461;netcoreapp3.1", &["out = T"]),
            ("netstandard2.0;net8.0", &["out = T"]),
        ] {
            let project = sdk(
                &format!(
                    "<TargetFrameworks>{frameworks}</TargetFrameworks><Nullable>enable</Nullable>"
                ),
                "",
            )
            .replace("</Project>", &format!("{conditional}\n</Project>"));
            let imported = import(&[("T.csproj", &project)], &["T.csproj"]).unwrap();
            assert_eq!(settings(&imported, ""), want, "{frameworks}");
        }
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
