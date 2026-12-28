use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::Path;

use dx_audit::locks::{BazelSource, parse_bazel_inputs};
use dx_plan::resolve::{QueryResult, QueryRunner};

use super::{ModuleSources, PARTIAL_QUERY};

struct Sources {
    base: String,
    queries: RefCell<Vec<String>>,
}

impl Sources {
    fn answer(code: i32, stdout: String) -> io::Result<QueryResult> {
        Ok(QueryResult {
            code: Some(code),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        })
    }
}

impl QueryRunner for Sources {
    fn run_info(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        Self::answer(0, format!("{}\n", self.base))
    }

    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        self.queries.borrow_mut().push(argv.join(" "));
        let location = format!("{}/external/declares+/BUILD.bazel:3:8", self.base);
        let declared = serde_json::json!({"type": "RULE", "rule": {
            "location": location,
            "attribute": [{"name": "kind", "stringValue": "@@package_metadata+//licenses/spdx:MIT"}],
        }});
        Self::answer(PARTIAL_QUERY, format!("{declared}\n"))
    }
}

#[test]
fn a_module_license_comes_from_its_files_or_its_declaration() {
    let scratch = dx_test_scratch::tempdir("dx-module-licenses-");
    let mit = spdx::license_id("MIT")
        .map(spdx::LicenseId::text)
        .unwrap_or_default();
    let write = |rel: &str, text: &str| {
        let path = scratch.path().join("external").join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        fs::write(path, text).expect("license");
    };
    write("files+/LICENSE", mit);
    write("files+/licenses/other.txt", "not a root license file");
    write("nested+/nested-1.2/COPYING", mit);
    write("declares+/README", "no license file");
    write("silent+/README", "no license file");

    let dep = |name: &str, version: &str| {
        format!(
            "\"https://bcr.example/modules/{name}/{version}/source.json\": \"{}\"",
            "0".repeat(64)
        )
    };
    let lock = format!(
        "{{\"lockFileVersion\": 26, \"registryFileHashes\": {{{}}}}}",
        [
            dep("files", "1.0"),
            dep("nested", "1.2.bcr.3"),
            dep("declares", "1.0"),
            dep("silent", "1.0"),
            dep("absent", "1.0"),
        ]
        .join(",")
    );
    let inventory = parse_bazel_inputs("module(name = \"app\")", &lock, &|_| Ok(String::new()))
        .expect("inventory");
    assert!(
        inventory
            .inputs
            .iter()
            .all(|input| input.source == BazelSource::Registry)
    );
    let sources = Sources {
        base: scratch.path().to_string_lossy().into_owned(),
        queries: RefCell::default(),
    };
    let licenses = ModuleSources {
        bazel_options: &[],
        offline: true,
        queries: &sources,
        startup: &[],
    }
    .licenses(scratch.path(), &inventory.inputs)
    .expect("licenses");
    let found: Vec<(&str, Option<&str>, bool)> = licenses
        .found
        .iter()
        .map(|((name, _), module)| (name.as_str(), module.license.as_deref(), module.has_text))
        .collect();
    assert_eq!(
        found,
        [
            ("declares", Some("MIT"), false),
            ("files", Some("MIT"), true),
            ("nested", Some("MIT"), true),
            ("silent", None, false),
        ]
    );
    assert_eq!(licenses.unread, ["absent@1.0"]);
    assert!(
        sources
            .queries
            .borrow()
            .iter()
            .all(|argv| argv.contains("--repository_disable_download"))
    );
}
