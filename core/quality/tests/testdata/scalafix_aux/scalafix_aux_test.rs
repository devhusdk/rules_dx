#[cfg(test)]
mod tests {

    use std::env;

    use dx_testing::{contains_bytes, read_runfile};
    use quality_result::decode_validated;

    const DIR: &str = "core/quality/tests/testdata/scalafix_aux";
    const FAILURES: [&str; 6] = [
        "unexpected error",
        "parse error",
        "command line error",
        "SemanticDB not found",
        "stale SemanticDB",
        "no files to check",
    ];

    fn result(name: &str) -> Vec<u8> {
        read_runfile(&format!("{DIR}/{name}-real-lint-scala.pb"))
    }

    fn has(bytes: &[u8], text: &str) -> bool {
        contains_bytes(bytes, text.as_bytes())
    }

    fn check_semantic(name: &str, source: &str, ty: &str) {
        let bytes = result(name);
        assert!(
            has(&bytes, &format!("{DIR}/{source}")),
            "{name}: {source} result missing"
        );
        assert!(
            has(&bytes, "ExplicitResultTypes") || has(&bytes, "Patch"),
            "{name}: ExplicitResultTypes patch missing"
        );
        assert!(
            has(&bytes, &format!(": {ty}")),
            "{name}: patch does not name {ty}"
        );
        for failure in FAILURES {
            assert!(
                !has(&bytes, failure),
                "{name}: scalafix failed with {failure}"
            );
        }
    }

    #[test]
    fn explicit_result_types_resolve_dependency_types() {
        check_semantic("uses_api", "UsesApi.scala", "Api");
        check_semantic("core_test", "CoreTest.scala", "Box");
        for suffix in env::var("SCALA_SUFFIXES")
            .expect("SCALA_SUFFIXES")
            .split(' ')
        {
            let source = if suffix.starts_with("_2_") {
                "Inferred2.scala"
            } else {
                "Inferred3.scala"
            };
            check_semantic(&format!("inferred{suffix}"), source, "ListMap");
        }
    }

    #[test]
    fn remove_unused_patches_scala_2_and_3() {
        let unused = result("unused_lib");
        assert!(
            has(&unused, &format!("{DIR}/Unused.scala")),
            "unused_lib: Unused.scala result missing"
        );
        assert!(has(&unused, "Patch"), "unused_lib: patch missing");
        let unused3 = result("unused3_lib");
        assert!(
            has(&unused3, &format!("{DIR}/Unused3.scala")),
            "unused3_lib: Unused3.scala result missing"
        );
        assert!(
            has(&unused3, "Patch"),
            "unused3_lib: RemoveUnused patch missing on Scala 3"
        );
    }

    fn applied(name: &str, source: &str) -> String {
        let decoded = decode_validated(&result(name)).expect("a valid result");
        let path = format!("{DIR}/{source}");
        let mut text = read_runfile(&path);
        for file in decoded.replacements.iter().filter(|file| file.path == path) {
            for edit in file.edits.iter().rev() {
                let start = usize::try_from(edit.start_byte).expect("start fits");
                let end = usize::try_from(edit.end_byte).expect("end fits");
                drop(text.splice(start..end, edit.replacement.iter().copied()));
            }
        }
        String::from_utf8(text).expect("UTF-8")
    }

    #[test]
    fn the_shipped_config_removes_an_unused_import() {
        for (name, source, object) in [
            ("imports_lib", "Imports.scala", "Imports"),
            ("imports3_lib", "Imports3.scala", "Imports3"),
        ] {
            assert_eq!(
                applied(name, source),
                format!(
                    "package scalafix_aux\n\nimport java.util.UUID\n\nobject {object} {{\n  def id: UUID = UUID.randomUUID()\n}}\n"
                ),
                "{name}"
            );
        }
    }
}
