#[cfg(test)]
mod tests {
    use serde as _;
    use support_matrix::runfiles_source::RunfilesSource;
    use support_matrix::{
        CONSUMER_LABELS_PATH, ROW_LABELS_PATH, Source, SupportMatrixError, generate,
    };
    use thiserror as _;
    use yaml_serde as _;

    #[test]
    fn the_checked_in_facts_generate_the_matrix() {
        let source = RunfilesSource::create().expect("runfiles");
        let facts = source
            .read("tools/docs/support_matrix/facts.json")
            .expect("facts");
        if let Err(error) = generate(&facts, &source) {
            panic!("{error}");
        }
    }

    #[test]
    fn a_row_test_missing_from_every_platform_file_fails() {
        struct Renamed<'input>(&'input RunfilesSource);
        impl Source for Renamed<'_> {
            fn read(&self, path: &str) -> Result<String, SupportMatrixError> {
                let text = self.0.read(path)?;
                if path != CONSUMER_LABELS_PATH {
                    return Ok(text);
                }
                Ok(text.replace(
                    "//tools/testing/consumer:android_consumer_test",
                    "//tools/testing/consumer:not_queried",
                ))
            }
        }
        let source = RunfilesSource::create().expect("runfiles");
        let facts = source
            .read("tools/docs/support_matrix/facts.json")
            .expect("facts");
        let error = generate(&facts, &Renamed(&source)).expect_err("an unqueried row test");
        assert!(
            matches!(&error, SupportMatrixError::UnqueriedLabel { label, .. } if label == "//tools/testing/consumer:not_queried"),
            "{error}"
        );
        assert!(
            error.to_string().contains("support_matrix:row_tests"),
            "{error}"
        );
    }

    #[test]
    fn a_row_tag_naming_no_row_fails() {
        struct WithRow<'input>(&'input RunfilesSource);
        impl Source for WithRow<'_> {
            fn read(&self, path: &str) -> Result<String, SupportMatrixError> {
                let text = self.0.read(path)?;
                if path != ROW_LABELS_PATH {
                    return Ok(text);
                }
                let mut labels: serde_json::Map<String, serde_json::Value> =
                    serde_json::from_str(&text).map_err(|source| SupportMatrixError::Json {
                        path: path.to_owned(),
                        source,
                    })?;
                let _unused1 = labels.insert("no_such_row".to_owned(), serde_json::json!([]));
                serde_json::to_string(&labels).map_err(|source| SupportMatrixError::Json {
                    path: path.to_owned(),
                    source,
                })
            }
        }
        let source = RunfilesSource::create().expect("runfiles");
        let facts = source
            .read("tools/docs/support_matrix/facts.json")
            .expect("facts");
        let error = generate(&facts, &WithRow(&source)).expect_err("a row tag naming no row");
        assert!(
            matches!(&error, SupportMatrixError::UnknownRow { row, .. } if row == "no_such_row")
                && error.to_string().contains("support_matrix:row_tests"),
            "{error}"
        );
    }

    #[test]
    fn a_removed_suite_test_fails_without_a_pending_or_not_applicable_entry() {
        let source = RunfilesSource::create().expect("runfiles");
        let facts = source
            .read("tools/docs/support_matrix/facts.json")
            .expect("facts");
        let mut value: serde_json::Value = serde_json::from_str(&facts).expect("facts parse");
        let languages: Vec<serde_json::Value> = value["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .filter(|row| row["section"] == "languages")
            .map(|row| row["name"].clone())
            .collect();
        let entries = value["conformance"]["entries"]
            .as_array_mut()
            .expect("conformance entries");
        let removed = entries
            .iter()
            .find(|err| {
                err["status"] == "run"
                    && err["capability"] == "build_test"
                    && languages.contains(&err["lang"])
            })
            .expect("a language runs build_test")["lang"]
            .clone();
        entries.retain(|err| !(err["lang"] == removed && err["capability"] == "build_test"));
        let error = generate(&value.to_string(), &source).expect_err("a removed suite test");
        assert!(error.to_string().contains("pending.bzl"), "{error}");
    }

    #[test]
    fn a_lang_json_platform_the_row_does_not_test_fails() {
        let source = RunfilesSource::create().expect("runfiles");
        let facts = source
            .read("tools/docs/support_matrix/facts.json")
            .expect("facts");
        let mut value: serde_json::Value = serde_json::from_str(&facts).expect("facts parse");
        let ids: Vec<serde_json::Value> = value["platforms"]
            .as_array()
            .expect("platforms")
            .iter()
            .map(|platform| platform["id"].clone())
            .collect();
        let targets: Vec<serde_json::Value> = value["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .filter(|row| row["section"] == "targets")
            .map(|row| row["name"].clone())
            .collect();
        let claimed = value["conformance"]["platforms"]
            .as_object_mut()
            .expect("lang.json platforms");
        let (row, platform) = targets
            .iter()
            .find_map(|name| {
                let list = claimed.get(name.as_str()?)?.as_array()?;
                let missing = ids.iter().find(|id| !list.contains(id))?;
                Some((name.as_str()?.to_owned(), missing.clone()))
            })
            .expect("a target row that leaves out a platform");
        claimed[&row]
            .as_array_mut()
            .expect("row platforms")
            .push(platform);
        let error =
            generate(&value.to_string(), &source).expect_err("an untested lang.json platform");
        assert!(
            matches!(&error, SupportMatrixError::LangPlatforms { row: got, .. } if *got == row),
            "{error}"
        );
    }
}
