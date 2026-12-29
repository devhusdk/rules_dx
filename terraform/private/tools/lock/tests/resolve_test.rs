#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use serde_json as _;
    use std::fs;
    use std::path::Path;

    use dx_lock::{Error, Outcome};
    use dx_lock_testing::NoFetch;
    use terraform_lock::{Registry, Terraform, json_requirements, requirements, satisfies};

    const MAIN: &str = "terraform {
  # required_providers { ignored = \"1\" }
  required_providers {
    null = {
      source  = \"hashicorp/null\"
      version = \"~> 3.2\"
    }
  }
}
";

    const SECOND: &str = "terraform {
  required_providers {
    null = {
      source  = \"registry.terraform.io/hashicorp/null\"
      version = \">= 3.2.3, != 3.2.3\"
    }
  }
}
";

    const SECOND_JSON: &str = r#"{
  "terraform": {
    "required_providers": {
      "null": {
        "source": "registry.terraform.io/hashicorp/null",
        "version": ">= 3.2.3, != 3.2.3"
      }
    }
  }
}
"#;

    const NULL_REQUESTS: [&str; 3] = [
        "https://registry.terraform.io/v1/providers/hashicorp/null/versions",
        "https://registry.terraform.io/v1/providers/hashicorp/null/3.2.4/download/darwin/arm64",
        "https://registry.terraform.io/v1/providers/hashicorp/null/3.2.4/download/linux/amd64",
    ];

    struct Site(RefCell<Vec<String>>);

    impl Registry for Site {
        fn get(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.0.borrow_mut().push(url.to_owned());
            let var = if url.ends_with("/versions") {
                "VERSIONS"
            } else if url.ends_with("/download/linux/amd64") {
                "DOWNLOAD_LINUX_AMD64"
            } else if url.ends_with("/download/darwin/arm64") {
                "DOWNLOAD_DARWIN_ARM64"
            } else {
                return Err(Error::new(format!("unexpected request {url}")));
            };
            fs::read(dx_testing::env_file(var)).map_err(|error| Error::new(error.to_string()))
        }
    }

    fn lock(dir: &Path, site: &Site) -> Result<Outcome, Error> {
        let hub = dx_families::hub("terraform").expect("terraform is registered");
        dx_lock_testing::lock(
            &Terraform::spec(hub),
            dir,
            &Terraform::new(site, hub),
            &NoFetch,
        )
    }

    #[test]
    fn the_registry_fixture_writes_the_golden_lock_for_two_platforms() {
        let dir = dx_lock_testing::dir_with(&[("main.tf", MAIN), ("second.tf", SECOND)]);
        let site = Site(RefCell::default());
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Written));
        assert_eq!(
            *site.0.borrow(),
            [
                "https://registry.terraform.io/v1/providers/hashicorp/null/versions",
                "https://registry.terraform.io/v1/providers/hashicorp/null/3.2.4/download/darwin/arm64",
                "https://registry.terraform.io/v1/providers/hashicorp/null/3.2.4/download/linux/amd64",
            ]
        );
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &dir.path().join("terraform.lock.json"),
            "terraform/private/tools/lock/testdata/golden.lock.json",
        );
        dx_lock_testing::assert_golden(
            "GOLDEN_STATE",
            &dir.path().join(".terraform.lock.hcl"),
            "terraform/private/tools/lock/testdata/golden.terraform.lock.hcl",
        );
        site.0.borrow_mut().clear();
        fs::write(dir.path().join("second.tf"), "").expect("second.tf");
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Written));
        assert!(site.0.borrow().is_empty());
    }

    #[test]
    fn a_provider_without_a_release_fails() {
        let dir = dx_lock_testing::dir_with(&[(
            "a.tf",
            "terraform { required_providers { null = { version = \"> 9\" } } }\n",
        )]);
        let error = lock(dir.path(), &Site(RefCell::default())).expect_err("no release");
        assert!(
            error.to_string().contains("no release satisfies"),
            "{error}"
        );
    }

    #[test]
    fn a_state_file_that_is_not_text_fails_and_is_kept() {
        let dir = dx_lock_testing::dir_with(&[("main.tf", MAIN)]);
        let state = dir.path().join(".terraform.lock.hcl");
        fs::write(&state, b"caf\xe9").expect("state");
        let error = lock(dir.path(), &Site(RefCell::default())).expect_err("not text");
        assert!(
            error.to_string().starts_with(".terraform.lock.hcl: "),
            "{error}"
        );
        assert_eq!(fs::read(&state).expect("kept"), b"caf\xe9");
    }

    #[test]
    fn sources_off_the_public_registry_fail() {
        let _error = requirements(
            "terraform { required_providers { x = { source = \"example.com/a/b\" } } }",
        )
        .unwrap_err();
        let found = requirements("terraform { required_providers { aws = \"~> 5.0\" } }")
            .expect("tilde constraint");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn source_addresses_compare_in_lowercase_like_terraform() {
        let found = requirements(
            "terraform { required_providers {
  a = { source = \"HashiCorp/Null\", version = \"~> 3.2\" }
  b = { source = \"Registry.Terraform.io/hashicorp/NULL\" }
  Null = \">= 3.0\"
} }",
        )
        .expect("mixed-case sources");
        let sources: Vec<&str> = found.iter().map(|item| item.source.as_str()).collect();
        assert_eq!(
            sources, ["registry.terraform.io/hashicorp/null"; 3],
            "{found:?}"
        );
    }

    #[test]
    fn an_unreadable_constraint_fails() {
        let _first = satisfies("1.0.0", "~> latest").unwrap_err();
        let _second = satisfies("1.0.0", ">= 1.x").unwrap_err();
    }

    #[test]
    fn constraints_follow_terraform() {
        for (version, constraint, holds) in [
            ("3.2.4", "~> 3.2", true),
            ("4.0.0", "~> 3.2", false),
            ("3.2.9", "~> 3.2.1", true),
            ("3.3.0", "~> 3.2.1", false),
            ("1.5.0", ">= 1.2, < 1.5", false),
            ("1.4.9", ">= 1.2, < 1.5", true),
            ("1.0.0", "!= 1.0.0", false),
            ("2.0.0", "", true),
            ("3.2.0", "= 3.2", true),
            ("v3.2.0", ">= 3.2.0", true),
            ("3.3.0-beta1", ">= 3.2", false),
            ("3.3.0rc1", "~> 3.2", false),
            ("6.0.0-beta1", "6.0.0-beta1", true),
            ("6.0.0-beta1", "= 6.0.0-beta1", true),
            ("6.0.0-beta1", "= 6.0.0-beta1, >= 5.0.0", true),
            ("6.0.0-beta2", "= 6.0.0-beta1", false),
            ("6.0.0-beta1", "= 6.0.0", false),
            ("6.0.0-beta1", ">= 6.0.0-beta1", false),
        ] {
            assert_eq!(
                satisfies(version, constraint),
                Ok(holds),
                "{version} {constraint}"
            );
        }
    }

    #[test]
    fn a_tf_json_file_joins_the_lock_like_a_tf_file() {
        let dir = dx_lock_testing::dir_with(&[("main.tf", MAIN), ("second.tf.json", SECOND_JSON)]);
        let site = Site(RefCell::default());
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Written));
        assert_eq!(*site.0.borrow(), NULL_REQUESTS);
        dx_lock_testing::assert_golden(
            "GOLDEN_STATE",
            &dir.path().join(".terraform.lock.hcl"),
            "terraform/private/tools/lock/testdata/golden.terraform.lock.hcl",
        );
        let written = fs::read_to_string(dir.path().join("terraform.lock.json")).expect("lock");
        assert!(written.contains("\"second.tf.json\""), "{written}");
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Fresh));
        fs::write(dir.path().join("second.tf.json"), "{}\n").expect("second.tf.json");
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Written));
        let state = fs::read_to_string(dir.path().join(".terraform.lock.hcl")).expect("state");
        assert!(state.contains("constraints = \"~> 3.2\"\n"), "{state}");
    }

    #[test]
    fn a_module_with_only_tf_json_files_locks() {
        let dir = dx_lock_testing::dir_with(&[("main.tf.json", SECOND_JSON)]);
        let site = Site(RefCell::default());
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Written));
        assert_eq!(*site.0.borrow(), NULL_REQUESTS);
    }

    #[test]
    fn json_requirements_read_block_arrays_strings_and_comments() {
        let mut found = json_requirements(
            r#"{
  "terraform": [
    {"required_providers": {"//": "pinned for CI", "null": {"source": "HashiCorp/Null", "version": "~> 3.2"}}},
    {"required_providers": [{"aws": "~> 5.0"}, {"random": {"source": "hashicorp/random"}}]}
  ],
  "resource": {"null_resource": {"x": {}}}
}"#,
        )
        .expect("JSON configuration");
        found.sort_by(|left, right| left.source.cmp(&right.source));
        let pairs: Vec<(&str, &str)> = found
            .iter()
            .map(|item| (item.source.as_str(), item.constraint.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("registry.terraform.io/hashicorp/aws", "~> 5.0"),
                ("registry.terraform.io/hashicorp/null", "~> 3.2"),
                ("registry.terraform.io/hashicorp/random", ""),
            ]
        );
        let error = json_requirements(r#"{"terraform": {"required_providers": {"x": 3}}}"#)
            .expect_err("a number is no requirement");
        assert!(error.to_string().contains("provider x"), "{error}");
        let _not_json = json_requirements("terraform {}").expect_err("HCL is not JSON");
    }

    #[test]
    fn heredocs_are_text_not_configuration() {
        let found = requirements(
            "locals {
  script = <<EOT
echo \"unbalanced
required_providers { fake = \"9.9\" }
EOT
  indented = <<-EOT
    # not a comment, \\ and \" stay text
    required_providers { other = { source = \"hashicorp/other\" } }
    EOT
}
terraform {
  required_providers {
    null = { source = \"hashicorp/null\", version = \"~> 3.2\" }
  }
}
",
        )
        .expect("heredocs");
        let pairs: Vec<(&str, &str)> = found
            .iter()
            .map(|item| (item.source.as_str(), item.constraint.as_str()))
            .collect();
        assert_eq!(pairs, [("registry.terraform.io/hashicorp/null", "~> 3.2")]);
    }
}
