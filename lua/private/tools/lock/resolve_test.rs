#[cfg(test)]
mod tests {
    use dx_lock::{Download, Error, Outcome, Spec};
    use dx_lock_testing::FixtureFetch;
    use lua_lock::{BASE, Lua};
    use serde_json as _;
    use std::fs;
    use std::path::Path;

    const APP: &str = "package = \"app\"\nversion = \"0.0-0\"\ndependencies = {\n  \"lua >= 5.1\", -- interpreter\n  \"mid ~> 2\",\n}\n";

    struct Site(FixtureFetch);

    impl Site {
        fn new() -> Self {
            Self(FixtureFetch::new(&[
                ("/manifest-5.5.json", "MANIFEST"),
                ("/mid-2.1-1.rockspec", "MID_21"),
                ("/mid-2.0-1.rockspec", "MID_20"),
                ("/leaf-1.2-0.rockspec", "LEAF"),
            ]))
        }
    }

    impl Download for Site {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.0.bytes(url)
        }
    }

    struct LeafModule(String);

    impl Download for LeafModule {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            if url.ends_with("/leaf-1.2-0.rockspec") {
                let text = fs::read_to_string(dx_testing::env_file("LEAF")).expect("fixture");
                return Ok(text.replace("\"leaf.lua\"", &self.0).into_bytes());
            }
            Site::new().bytes(url)
        }
    }

    fn archives() -> FixtureFetch {
        FixtureFetch::new(&[("/leaf-1.2.tar.gz", "LEAF"), ("/v2.1.tar.gz", "MID_21")])
    }

    fn set(manifest: &str) -> dx_lock_testing::TempDir {
        dx_lock_testing::dir_with(&[("app.rockspec", manifest)])
    }

    fn lock(dir: &Path, site: &dyn Download) -> Result<Outcome, Error> {
        let hub = dx_families::hub("luarocks").expect("luarocks is registered");
        let spec = Spec::from(hub);
        dx_lock_testing::lock(&spec, dir, &Lua::new(&spec, BASE, site), &archives())
    }

    fn fetched(site: &Site) -> Vec<String> {
        site.0
            .asked()
            .iter()
            .map(|url| url.trim_start_matches(&format!("{BASE}/")).to_owned())
            .collect()
    }

    #[test]
    fn the_registry_fixture_writes_the_golden_lock() {
        assert_eq!(
            fs::read_to_string(dx_testing::env_file("APP")).expect("fixture"),
            APP
        );
        let dir = set(APP);
        let site = Site::new();
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Written));
        assert_eq!(
            fetched(&site),
            [
                "manifest-5.5.json",
                "mid-2.1-1.rockspec",
                "leaf-1.2-0.rockspec"
            ]
        );
        let hub = dx_families::hub("luarocks").expect("luarocks is registered");
        let actual = dir.path().join(hub.lock.as_deref().expect("lock"));
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &actual,
            "lua/private/tools/lock/testdata/golden.lock.json",
        );
    }

    #[test]
    fn unchanged_rocks_are_kept_without_a_download() {
        let dir = set(APP);
        assert_eq!(lock(dir.path(), &Site::new()), Ok(Outcome::Written));
        fs::write(dir.path().join("app.rockspec"), format!("{APP}\n")).expect("manifest");
        let site = Site::new();
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Written));
        assert_eq!(fetched(&site), Vec::<String>::new());
    }

    #[test]
    fn a_bound_no_release_meets_fails_with_the_rock() {
        let dir = set(&APP.replace("~> 2", ">= 4"));
        let error = lock(dir.path(), &Site::new()).expect_err("refused");
        assert!(
            error
                .to_string()
                .contains("mid has no release that satisfies its dependencies"),
            "{error}"
        );
    }

    #[test]
    fn a_pessimistic_bound_keeps_every_part_it_names_like_luarocks() {
        let dir = set(&APP.replace("~> 2", "~> 2.0"));
        let site = Site::new();
        drop(lock(dir.path(), &site));
        assert_eq!(
            fetched(&site),
            [
                "manifest-5.5.json",
                "mid-2.0-1.rockspec",
                "leaf-1.2-0.rockspec"
            ]
        );
    }

    #[test]
    fn a_rockspec_that_runs_code_fails() {
        let dir = set(&APP.replace("\"mid ~> 2\"", "require(\"mid\")"));
        let error = lock(dir.path(), &Site::new()).expect_err("refused");
        assert!(error.to_string().contains("app.rockspec"), "{error}");
    }

    #[test]
    fn a_module_path_outside_the_source_fails() {
        for path in [
            "src\\leaf.lua",
            "C:/src/leaf.lua",
            "c:leaf.lua",
            "/leaf.lua",
            "../leaf.lua",
        ] {
            let dir = set(APP);
            let error = lock(dir.path(), &LeafModule(format!("{path:?}"))).expect_err("refused");
            assert!(
                error
                    .to_string()
                    .contains("it must be a relative path inside the source"),
                "{path}: {error}"
            );
        }
    }

    #[test]
    fn string_escapes_decode_like_lua() {
        for literal in [
            r#""le\97f.lua""#,
            r#""l\x65af.lua""#,
            r#""\u{6C}eaf.lua""#,
            "'leaf\\z\n  .lua'",
        ] {
            let dir = set(APP);
            assert_eq!(
                lock(dir.path(), &LeafModule(literal.to_owned())),
                Ok(Outcome::Written),
                "{literal}"
            );
        }
        for literal in [r#""\x2e\x2e/leaf.lua""#, r#""\46\46/leaf.lua""#] {
            let dir = set(APP);
            let error = lock(dir.path(), &LeafModule(literal.to_owned())).expect_err("refused");
            assert!(
                error
                    .to_string()
                    .contains("it must be a relative path inside the source"),
                "{literal}: {error}"
            );
        }
        for (literal, message) in [
            (r#""\q.lua""#, "invalid escape \\q"),
            (r#""\x2g.lua""#, "\\x needs two hex digits"),
            (r#""\xff.lua""#, "escape for code 255"),
        ] {
            let dir = set(APP);
            let error = lock(dir.path(), &LeafModule(literal.to_owned())).expect_err("refused");
            assert!(error.to_string().contains(message), "{literal}: {error}");
        }
    }

    struct LeafRockspec(&'static str);

    impl Download for LeafRockspec {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            if url.ends_with("/leaf-1.2-0.rockspec") {
                return Ok(self.0.as_bytes().to_vec());
            }
            Site::new().bytes(url)
        }
    }

    const UPSTREAM_STYLE: &str = r#"
local name = "leaf"
local release = "1.2.0"
package = name
version = ("%s-%s"):format("1.2", "0")
source = { url = "https://example.com/" .. name .. "-1.2.tar.gz" }
if release == "scm" then
  source.branch = "master"
elseif release == "dev" then
  source.branch = "dev"
else
  source.tag = "v" .. release
end
if release ~= "scm" then source.dir = "leaf-1.2" end
build = { type = "builtin", modules = { ["leaf"] = source.tag .. "/leaf.lua", ["pair"] = source.tag .. "/pair/init.lua" } }
"#;

    #[test]
    fn statements_published_rockspecs_use_are_read() {
        let dir = set(APP);
        assert_eq!(
            lock(dir.path(), &LeafRockspec(UPSTREAM_STYLE)),
            Ok(Outcome::Written)
        );
        let written = fs::read_to_string(dir.path().join("luarocks.lock.json")).expect("lock");
        assert!(written.contains("v1.2.0/leaf.lua"), "{written}");
    }

    const PER_PLATFORM: &str = r#"
package = "leaf"
version = "1.2-0"
local base = "https://example.com/"
source = { url = base .. "leaf-1.2.tar.gz", branch = (version == "scm") and "master" or nil }
local function make_platform(plat)
  local libraries = { linux = { "rt" }, win32 = { "winmm" } }
  return {
    modules = {
      ["leaf.core"] = { sources = { "src/core.c" }, libraries = libraries[plat], defines = { "A" } },
    },
  }
end
build = {
  type = "builtin",
  platforms = { linux = make_platform("linux"), win32 = make_platform("win32") },
  modules = { ["leaf.init"] = "leaf/init.lua", ["leaf.one"] = "src/one.c" },
}
"#;

    #[test]
    fn c_modules_are_locked_for_each_system_that_builds_them() {
        let dir = set(APP);
        assert_eq!(
            lock(dir.path(), &LeafRockspec(PER_PLATFORM)),
            Ok(Outcome::Written)
        );
        let hub = dx_families::hub("luarocks").expect("luarocks is registered");
        let text =
            fs::read_to_string(dir.path().join(hub.lock.as_deref().expect("lock"))).expect("lock");
        let written: serde_json::Value = serde_json::from_str(&text).expect("json");
        let leaf = written["packages"]
            .as_array()
            .expect("packages")
            .iter()
            .find(|package| package["name"] == "leaf")
            .expect("leaf");
        let core = &leaf["extra"]["c_modules"]["leaf.core"];
        assert_eq!(core["linux"]["libraries"], serde_json::json!(["rt"]));
        assert_eq!(core["windows"]["libraries"], serde_json::json!(["winmm"]));
        assert!(core.get("macos").is_none(), "{core}");
        let one = &leaf["extra"]["c_modules"]["leaf.one"];
        assert_eq!(one["macos"]["sources"], serde_json::json!(["src/one.c"]));
        assert_eq!(
            leaf["provides"],
            serde_json::json!(["leaf", "leaf.core", "leaf.one"])
        );
        assert_eq!(
            leaf["extra"]["lua_modules"],
            serde_json::json!({ "leaf.init": "leaf/init.lua" })
        );
    }
}
