#[cfg(test)]
mod tests {
    use std::env;

    use dx_import::{Imported, Request};
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::resolve_runfiles;

    const LOGIC: &str = r#"local v = "1.2.0"
rockspec_format = "3.0"
package = "own"
version = v .. "-1"
source = { url = "https://example.com/own-" .. v .. ".tar.gz" }
local json = "dkjson >= 2.5"
dependencies = { "lua >= 5.1", json, "luafilesystem", platforms = { windows = { "winapi 1.4" } } }
test_dependencies = { "busted ~> 2.0" }
build = {
  type = "builtin",
  modules = { ["own.core"] = "own/core.lua", ["end"] = "end.lua", own = { sources = { "a.c" } } },
}
"#;

    const LOGIC_OUT: &str = r#"rockspec_format = "3.0"
package = "own"
version = "1.2.0-1"
source = {
  url = "https://example.com/own-1.2.0.tar.gz",
}
dependencies = {
  "dkjson >= 2.5",
  "lua >= 5.1",
  "luafilesystem",
  platforms = {
    windows = { "winapi 1.4" },
  },
}
test_dependencies = {
  "busted ~> 2.0",
}
build = {
  modules = {
    ["end"] = "end.lua",
    own = {
      sources = {
        "a.c",
      },
    },
    ["own.core"] = "own/core.lua",
  },
  type = "builtin",
}
"#;

    fn import(files: &[(&str, &str)], asked: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("lua-import-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let driver = resolve_runfiles(&env::var("DRIVER").unwrap());
        let request = Request {
            files: asked.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        };
        lua_import::import(&driver, &request).map_err(|error| error.to_string())
    }

    #[test]
    fn lua_reads_the_rocks_and_dx_writes_them_plain() {
        for (files, asked, manifest, left) in [
            (
                &[("own-1.2.0-1.rockspec", LOGIC)][..],
                &["own-1.2.0-1.rockspec"][..],
                LOGIC_OUT,
                &[][..],
            ),
            (
                &[
                    (
                        "a/a-1-1.rockspec",
                        "package = \"a\"\ndependencies = { \"lpeg\" }\n",
                    ),
                    (
                        "z-1-1.rockspec",
                        "package = \"z\"\ndependencies = { \"say\" }\n",
                    ),
                ],
                &["a/a-1-1.rockspec", "z-1-1.rockspec"],
                "package = \"z\"\ndependencies = {\n  \"lpeg\",\n  \"say\",\n}\n",
                &["a/a-1-1.rockspec: the source, the description and the build of this rock"],
            ),
        ] {
            let imported = import(files, asked).unwrap();
            assert_eq!(imported.manifest, manifest);
            let unmoved: Vec<String> = imported
                .unmoved
                .iter()
                .map(|entry| {
                    let line = entry.line.map_or_else(String::new, |line| line.to_string());
                    format!("{}:{line} {}", entry.file, entry.what)
                })
                .collect();
            assert_eq!(unmoved, left);
        }
    }

    #[test]
    fn a_rockspec_that_lua_refuses_is_an_error_that_names_it() {
        for (text, reason) in [
            ("package = missing()\n", "missing"),
            ("package = \"own\n", "unfinished"),
        ] {
            let error =
                import(&[("app/o-1-1.rockspec", text)], &["app/o-1-1.rockspec"]).unwrap_err();
            assert!(error.starts_with("app/o-1-1.rockspec: "), "{error}");
            assert!(error.contains(reason), "{error}");
        }
    }
}
