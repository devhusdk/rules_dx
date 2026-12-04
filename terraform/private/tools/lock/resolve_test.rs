//! Terraform lock resolution tests.

#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use serde_json as _;
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    use dx_lock::{Args, Error, Outcome, run};
    use dx_lock_testing::NoFetch;
    use terraform_lock::{Registry, Terraform, requirements, satisfies};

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
        run(
            &Terraform::spec(hub),
            &Args {
                dir: dir.to_owned(),
                check: false,
                upgrade: Vec::new(),
            },
            &Terraform::new(site, hub),
            &NoFetch,
        )
    }

    #[test]
    fn the_registry_fixture_writes_the_golden_lock_for_two_platforms() {
        let dir = tempdir().expect("set directory");
        fs::write(dir.path().join("main.tf"), MAIN).expect("main.tf");
        fs::write(dir.path().join("second.tf"), SECOND).expect("second.tf");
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
        dx_testing::snapshot_diff(
            &dx_testing::env_file("GOLDEN"),
            &dir.path().join("terraform.lock.json"),
            Some("terraform/private/tools/lock/testdata/golden.lock.json"),
        )
        .expect("the lock is the golden lock");
        dx_testing::snapshot_diff(
            &dx_testing::env_file("GOLDEN_STATE"),
            &dir.path().join(".terraform.lock.hcl"),
            Some("terraform/private/tools/lock/testdata/golden.terraform.lock.hcl"),
        )
        .expect("the state is the golden state");
        site.0.borrow_mut().clear();
        fs::write(dir.path().join("second.tf"), "").expect("second.tf");
        assert_eq!(lock(dir.path(), &site), Ok(Outcome::Written));
        assert!(site.0.borrow().is_empty());
    }

    #[test]
    fn a_provider_without_a_release_fails() {
        let dir = tempdir().expect("set directory");
        fs::write(
            dir.path().join("a.tf"),
            "terraform { required_providers { null = { version = \"> 9\" } } }\n",
        )
        .expect("a");
        let error = lock(dir.path(), &Site(RefCell::default())).expect_err("no release");
        assert!(
            error.to_string().contains("no release satisfies"),
            "{error}"
        );
    }

    #[test]
    fn sources_off_the_public_registry_fail() {
        assert!(
            requirements(
                "terraform { required_providers { x = { source = \"example.com/a/b\" } } }"
            )
            .is_err()
        );
        let found = requirements("terraform { required_providers { aws = \"~> 5.0\" } }")
            .expect("tilde constraint");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn an_unreadable_constraint_fails() {
        assert!(satisfies("1.0.0", "~> latest").is_err());
        assert!(satisfies("1.0.0", ">= 1.x").is_err());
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
        ] {
            assert_eq!(
                satisfies(version, constraint),
                Ok(holds),
                "{version} {constraint}"
            );
        }
    }
}
