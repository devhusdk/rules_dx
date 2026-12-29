#[cfg(test)]
mod tests {
    use dx_import::{Imported, Request};
    use dx_lock::{Download, Error};
    use dx_test_scratch::{tempdir, write_file};

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    struct Registry;

    impl Download for Registry {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            if url.ends_with(&format!("vcpkg/{COMMIT}/versions/baseline.json")) {
                return Ok(br#"{"default":{"fmt":{"baseline":"10.2.1","port-version":1},"zlib":{"baseline":"1.3","port-version":0}}}"#.to_vec());
            }
            let name = url
                .strip_prefix("https://bcr.bazel.build/modules/")
                .and_then(|rest| rest.strip_suffix("/metadata.json"))
                .ok_or_else(|| Error::missing("HTTP 404"))?;
            let versions = match name {
                "fmt" => r#"["9.1.0","10.2.0","10.2.1","10.2.1.bcr.1","11.0.2"]"#,
                "zlib" => r#"["1.2.13","1.3.1","1.3.1.bcr.10","1.3.1.bcr.9","1.4"]"#,
                "boost.program_options" => r#"["1.88.0.bcr.1"]"#,
                "googletest" => r#"["1.17.0"]"#,
                "nlohmann_json" => r#"["3.11.3","3.12.0"]"#,
                "openssl" => r#"["3.3.1.bcr.1","3.5.5.bcr.0","4.0.1.bcr.0"]"#,
                "poco" => r#"["1.0-rc1","1.0-rc2"]"#,
                "broken" => "{",
                "gsl" | "llvm" => r#"["1.0"]"#,
                _ => return Err(Error::missing("HTTP 404")),
            };
            Ok(
                format!(
                    r#"{{"versions":{versions},"yanked_versions":{{"4.0.1.bcr.0":"broken"}}}}"#
                )
                .into_bytes(),
            )
        }
    }

    fn import(files: &[(&str, &str)], asked: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("cc-import-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let request = Request {
            files: asked.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        };
        cc_import::import(&request, &Registry).map_err(|error| error.to_string())
    }

    fn shown(imported: &Imported) -> (String, Vec<String>) {
        assert_eq!(imported.manifest, "");
        let modules: Vec<String> = imported
            .modules
            .iter()
            .map(|(name, version)| format!("{name} {version}"))
            .collect();
        let mut notes: Vec<String> = imported.unmoved.iter().map(ToString::to_string).collect();
        notes.sort();
        (modules.join(", "), notes)
    }

    #[track_caller]
    fn check(files: &[(&str, &str)], asked: &[&str], modules: &str, notes: &[&str]) {
        let imported = import(files, asked).unwrap();
        let (found, unmoved) = shown(&imported);
        assert_eq!(found, modules, "{unmoved:?}");
        assert_eq!(unmoved.len(), notes.len(), "{unmoved:?}");
        for (note, wanted) in unmoved.iter().zip(notes) {
            assert!(note.starts_with(wanted), "{note}\n{wanted}");
        }
    }

    #[test]
    fn a_vcpkg_manifest_takes_the_versions_of_its_baseline() {
        let manifest = format!(
            r#"{{
  "name": "shop",
  "builtin-baseline": "{COMMIT}",
  "dependencies": [
    "fmt",
    {{"name": "zlib", "version>=": "1.2.13#2"}},
    {{"name": "vcpkg-cmake", "host": true}},
    {{"name": "shop", "features": ["tests"]}},
    {{"name": "openssl", "version>=": "3.4.0", "features": ["fips"], "platform": "!windows"}},
    "gsl",
    "boost-program-options"
  ],
  "features": {{"tests": {{"description": "t", "dependencies": ["gtest", "nlohmann-json"]}}}},
  "overrides": [{{"name": "nlohmann-json", "version": "3.11.3"}}]
}}"#
        );
        check(
            &[("vcpkg.json", &manifest)],
            &["vcpkg.json"],
            "boost.program_options 1.88.0.bcr.1, fmt 10.2.1.bcr.1, googletest 1.17.0, nlohmann_json 3.11.3, openssl 3.5.5.bcr.0, zlib 1.3.1.bcr.10",
            &[
                "vcpkg.json: gsl; the Bazel Central Registry does not have it",
                "vcpkg.json: openssl 3.4.0; the Bazel Central Registry does not have that version, so MODULE.bazel has 3.5.5",
                "vcpkg.json: openssl for !windows; ",
                "vcpkg.json: openssl[fips]; features do not move",
                "vcpkg.json: zlib 1.3; the Bazel Central Registry does not have that version, so MODULE.bazel has 1.3.1",
            ],
        );
    }

    #[test]
    fn vcpkg_registries_ports_and_versions() {
        let own = r#"{"default-registry":{"kind":"git","repository":"https://example.com/ports","baseline":"x"},"registries":[{"kind":"git","packages":["acme-*","fmt"]}],"overlay-ports":["ports"]}"#;
        let builtin = format!(
            r#"{{"dependencies":["fmt"],"vcpkg-configuration":{{"default-registry":{{"kind":"git","repository":"https://github.com/microsoft/vcpkg","baseline":"{COMMIT}"}}}}}}"#
        );
        let gone = r#"{"dependencies":["fmt"],"builtin-baseline":"main"}"#;
        for (files, asked, modules, notes) in [
            (
                vec![
                    (
                        "vcpkg.json",
                        r#"{"dependencies":["acme-log","fmt","patched","zlib"]}"#,
                    ),
                    ("vcpkg-configuration.json", own),
                    (
                        "ports/patched/vcpkg.json",
                        r#"{"dependencies":["openssl"]}"#,
                    ),
                    ("ports/patched/portfile.cmake", ""),
                ],
                &["vcpkg.json", "ports/patched/vcpkg.json"][..],
                "zlib 1.4",
                &[
                    "vcpkg.json: acme-log; it comes from your own registry",
                    "vcpkg.json: fmt; it comes from your own registry",
                    "vcpkg.json: patched; it comes from your own registry",
                ][..],
            ),
            (
                vec![("vcpkg.json", builtin.as_str())],
                &["vcpkg.json"][..],
                "fmt 10.2.1.bcr.1",
                &[][..],
            ),
            (
                vec![("vcpkg.json", gone)],
                &["vcpkg.json"][..],
                "fmt 11.0.2",
                &["vcpkg.json: baseline main; "][..],
            ),
        ] {
            check(&files, asked, modules, notes);
        }
    }

    #[test]
    fn a_conanfile_txt_moves_its_requires() {
        check(
            &[(
                "conanfile.txt",
                "# app\n[requires]\nfmt/10.2.1#rev # logs\nzlib/[>=1.2 <1.4]\nopenssl/[~3.3 || ^3.5, include_prerelease]\nacme/1.0@acme/stable\npoco/1.0@\nllvm/19.1\n[test_requires]\ngtest/1.17.0\n[tool_requires]\ncmake/3.30\n[options]\nfmt/*:shared=True\nzlib/*:shared=True\n[generators]\nCMakeDeps\n",
            )],
            &["conanfile.txt"],
            "fmt 10.2.1.bcr.1, googletest 1.17.0, openssl 3.5.5.bcr.0, poco 1.0-rc1, zlib 1.3.1.bcr.10",
            &[
                "conanfile.txt:12: cmake/3.30; tools do not move",
                "conanfile.txt:14: fmt/*:shared=True; options do not move",
                "conanfile.txt:6: acme/1.0@acme/stable; it is not a package of Conan Center",
                "conanfile.txt:7: poco/1.0; the Bazel Central Registry does not have that version",
                "conanfile.txt:8: llvm/19.1; the Bazel Central Registry does not have it",
            ],
        );
    }

    const RECIPE: &str = r#"from conan import ConanFile

class App(ConanFile):
    """requires = "gone/1.0" """
    name = "app"
    requires = (
        ("fmt/9.1.0", "override"),
        "nlohmann_json/3.11.3",
    )
    test_requires = "gtest/1.17.0"
    tool_requires = ["cmake/3.30"]

    def requirements(self):
        self.requires("zlib/[*]", transitive_headers=True)
        self.requires(f"openssl/{self.ssl}")
        for item in self.conan_data["requirements"]:
            self.requires(item)
        if self.settings.os == "Linux":
            self.requires("boost-program-options/1.88.0", options={"shared": True})
        else:
            for _ in range(1):
                self.requires("fmt/9.1.0")
"#;

    #[test]
    fn a_conanfile_py_is_read_and_not_run() {
        let hand = "dx reads conanfile.py and does not run it";
        check(
            &[
                ("conanfile.py", RECIPE),
                (
                    "conan.lock",
                    r#"{"version":"0.5","requires":["zlib/1.2.13#a%1"]}"#,
                ),
                ("test_package/conanfile.py", "requires = \"poco/1.0\"\n"),
            ],
            &["conanfile.py", "test_package/conanfile.py"],
            "boost.program_options 1.88.0.bcr.1, fmt 9.1.0, googletest 1.17.0, nlohmann_json 3.11.3, zlib 1.2.13",
            &[
                "conanfile.py:11: cmake/3.30; tools do not move",
                &format!("conanfile.py:15: self.requires(f\"openssl/{{self.ssl}}\"); {hand}"),
                &format!("conanfile.py:17: self.requires(item); {hand}"),
                "conanfile.py:19: boost-program-options/1.88.0 under `if self.settings.os == \"Linux\":`; MODULE.bazel always has it",
                "conanfile.py:22: fmt/9.1.0 under `else:`; MODULE.bazel always has it",
            ],
        );
    }

    #[test]
    fn two_files_share_the_newest_version() {
        check(
            &[
                ("conanfile.txt", "[requires]\nfmt/9.1.0\n"),
                ("vcpkg.json", r#"{"dependencies":["fmt"]}"#),
                ("tools/conanfile.txt", "[requires]\nfmt/10.2.0\n"),
            ],
            &["conanfile.txt", "tools/conanfile.txt", "vcpkg.json"],
            "fmt 10.2.0",
            &["conanfile.txt:2: fmt/9.1.0; MODULE.bazel has 10.2.0, which another entry asks for"],
        );
    }

    #[test]
    fn broken_input_is_named() {
        for (name, text, wanted) in [
            ("vcpkg.json", "{", "vcpkg.json: "),
            (
                "vcpkg.json",
                r#"{"dependencies":["broken"]}"#,
                "https://bcr.bazel.build/modules/broken",
            ),
            ("conanfile.py", "requires = \"fmt/1\n", "conanfile.py: "),
            ("conanfile.py", "x = '''a\n", "conanfile.py: "),
        ] {
            let error = import(&[(name, text)], &[name]).unwrap_err();
            assert!(error.starts_with(wanted), "{error}");
        }
    }
}
