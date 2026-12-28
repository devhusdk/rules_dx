use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

use serde_json::Value;

const EXTENSION: &str = "@@rules_py+//py:extensions.bzl%python_interpreters";

const FACT_PREFIX: &str = "release_index_";

const FILE_HEADER: &str = "+++ b/py/private/interpreter/pinned_pbs_index.bzl\n";

const DOCSTRING: &str =
    r#""""python-build-standalone file names and digests, copied from SHA256SUMS.""""#;

fn index(lock: &str) -> Result<Vec<String>, String> {
    let lock: Value = serde_json::from_str(lock).map_err(|error| error.to_string())?;
    let mut lines = vec![
        DOCSTRING.to_owned(),
        String::new(),
        "PBS_INDEX = {".to_owned(),
    ];
    let facts = lock
        .get("facts")
        .and_then(|facts| facts.get(EXTENSION)?.as_object())
        .into_iter()
        .flatten()
        .filter(|&(key, _)| key.starts_with(FACT_PREFIX));
    for (release, assets) in facts {
        lines.push(format!("    \"{release}\": {{"));
        for (key, asset) in assets.as_object().into_iter().flatten() {
            let field = |name: &str| {
                asset
                    .get(name)
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{release}: {key} has no {name}"))
            };
            let (filename, sha256) = (field("filename")?, field("sha256")?);
            lines.push(format!(
                "        \"{key}\": (\"{filename}\", \"{sha256}\"),"
            ));
        }
        lines.push("    },".to_owned());
    }
    if lines.len() == 3 {
        return Err(format!(
            "the facts of {EXTENSION} hold no {FACT_PREFIX}* entry; run dx update --apply"
        ));
    }
    lines.push("}".to_owned());
    Ok(lines)
}

fn moved(patch: &str, lock: &str) -> Result<String, String> {
    let (before, hunk) = patch
        .split_once(FILE_HEADER)
        .ok_or_else(|| format!("the patch has no line {}", FILE_HEADER.trim_end()))?;
    if hunk.contains("\ndiff --git ") {
        return Err("the index must be the last file of the patch".to_owned());
    }
    let lines = index(lock)?;
    let mut out = format!("{before}{FILE_HEADER}@@ -0,0 +1,{} @@\n", lines.len());
    for line in lines {
        out.push('+');
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

fn run(args: &[String]) -> Result<(), String> {
    let [lock, patch, out] = args else {
        return Err("usage: pbs_index <MODULE.bazel.lock> <patch> <out>".to_owned());
    };
    let read = |path: &String| {
        fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))
    };
    let text = moved(&read(patch)?, &read(lock)?)?;
    fs::write(out, text).map_err(|error| format!("cannot write {out}: {error}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _written = writeln!(io::stderr(), "pbs_index: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PATCH: &str = "\
Why: a reason
diff --git a/a.bzl b/a.bzl
--- a/a.bzl
+++ b/a.bzl
@@ -1,1 +1,1 @@
-old
+new
diff --git a/py/private/interpreter/pinned_pbs_index.bzl b/py/private/interpreter/pinned_pbs_index.bzl
new file mode 100644
--- /dev/null
+++ b/py/private/interpreter/pinned_pbs_index.bzl
";

    const OLD: &str = "@@ -0,0 +1,1 @@\n+PBS_INDEX = {\"release_index_v2_20260303\": {}}\n";

    fn lock(facts: &Value) -> String {
        json!({"facts": {EXTENSION: facts}}).to_string()
    }

    #[test]
    fn the_index_follows_the_lock_and_the_rest_of_the_patch_stays() {
        let facts = json!({
            "other": {"3.12/a/default": {}},
            "release_index_v2_20261201": {
                "3.12/a/default": {"filename": "one.tar.gz", "full_version": "3.12.1", "sha256": "aa"},
                "3.13/a/default": {"filename": "two.tar.gz", "full_version": "3.13.1", "sha256": "bb"},
            },
        });
        let want = format!(
            "{PATCH}@@ -0,0 +1,8 @@
+{DOCSTRING}
+
+PBS_INDEX = {{
+    \"release_index_v2_20261201\": {{
+        \"3.12/a/default\": (\"one.tar.gz\", \"aa\"),
+        \"3.13/a/default\": (\"two.tar.gz\", \"bb\"),
+    }},
+}}
"
        );
        let text = moved(&format!("{PATCH}{OLD}"), &lock(&facts)).expect("patch");
        assert_eq!(text, want);
        assert_eq!(moved(&text, &lock(&facts)), Ok(text));
    }

    #[test]
    fn a_lock_or_patch_that_cannot_give_the_index_is_an_error() {
        let good = lock(&json!({"release_index_v2_1": {"k": {"filename": "f", "sha256": "a"}}}));
        let no_digest = lock(&json!({"release_index_v2_1": {"k": {"filename": "f"}}}));
        let whole = format!("{PATCH}{OLD}");
        let followed = format!("{whole}diff --git a/z.bzl b/z.bzl\n");
        for (patch, lock, named) in [
            (whole.as_str(), "{}", EXTENSION),
            (&whole, &no_digest, "k has no sha256"),
            (OLD, &good, "the patch has no line"),
            (&followed, &good, "last file"),
        ] {
            let error = moved(patch, lock).expect_err(named);
            assert!(error.contains(named), "{error}");
        }
    }
}
