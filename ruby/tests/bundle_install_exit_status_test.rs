#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, env_rlocation, read, write};
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Output};

    const BUILD_FILES: [&str; 3] = ["gem_make.out", "ext/mkmf.log", "ext/Makefile"];
    const GEM_FILES: [&str; 2] = ["ext/extconf.rb", "Makefile"];
    const BUNDLER_SHIMS: &[&str] = if cfg!(windows) {
        &["bundler", "bundler.cmd"]
    } else {
        &["bundler"]
    };

    fn script(name: &str) -> String {
        format!("{name}.{}", if cfg!(windows) { "cmd" } else { "sh" })
    }

    fn exits(code: i32) -> String {
        script(&format!("exit_{code}"))
    }

    fn expand(template: &str, binstubs: i32) -> String {
        let shell = if cfg!(windows) { "%ComSpec% /c" } else { "sh" };
        template
            .replace("{env}", "")
            .replace("{relative_dir}", "../../")
            .replace("{ruby_path}", shell)
            .replace("{extra_args}", "")
            .replace("{preload}", "")
            .replace("{binstubs_cmd}", &format!("{shell} {}", exits(binstubs)))
    }

    fn install(template: &str, work: &Path, bundle: i32, binstubs: i32) -> Output {
        let gem = work.join("vendor/bundle/gem");
        fs::create_dir_all(gem.join("ext")).expect("create gem dir");
        for file in BUILD_FILES.iter().chain(&GEM_FILES) {
            write(&gem.join(file), "");
        }
        let bin = work.join("bin/private");
        fs::create_dir_all(&bin).expect("create binstubs dir");
        for shim in BUNDLER_SHIMS.iter().chain(&["rspec"]) {
            write(&bin.join(shim), "");
        }
        let (exit, program, args): (_, _, &[&str]) = if cfg!(windows) {
            ("@exit /b", "cmd", &["/c"])
        } else {
            ("exit", "bash", &[])
        };
        for code in [bundle, binstubs] {
            write(&work.join(exits(code)), format!("{exit} {code}\n"));
        }
        let name = script("install");
        write(&work.join(&name), expand(template, binstubs));
        Command::new(program)
            .args(args)
            .arg(name)
            .args(["vendor/bundle", "bin/private"])
            .arg(exits(bundle))
            .arg("reproducible_paths.rb")
            .current_dir(work)
            .run_output()
            .expect("the shell must run")
    }

    #[test]
    fn bundle_install_reports_the_first_failure_and_removes_build_files() {
        let template = read(&env_rlocation("TEMPLATE"));
        for (bundle, binstubs, expected) in [(0, 0, 0), (7, 0, 7), (0, 9, 9), (7, 9, 7)] {
            let scratch = dx_test_scratch::tempdir("dx-bundle-install-");
            let work = scratch.path();
            assert_eq!(
                install(&template, work, bundle, binstubs).status.code(),
                Some(expected),
                "install exits {bundle}, binstubs exit {binstubs}"
            );
            let gem = work.join("vendor/bundle/gem");
            for file in BUILD_FILES {
                assert!(!gem.join(file).exists(), "{file} was kept");
            }
            for file in GEM_FILES {
                assert!(gem.join(file).exists(), "{file} was removed");
            }
            let bin = work.join("bin/private");
            for shim in BUNDLER_SHIMS {
                assert!(!bin.join(shim).exists(), "{shim} was kept");
            }
            assert!(bin.join("rspec").exists(), "rspec was removed");
        }
    }

    #[test]
    fn only_a_gem_that_failed_prints_its_log() {
        let template = read(&env_rlocation("TEMPLATE"));
        for (bundle, printed) in [(0, false), (7, true)] {
            let scratch = dx_test_scratch::tempdir("dx-bundle-install-log-");
            let work = scratch.path();
            for (gem, log) in [("pg", "cannot find -lpq"), ("json", "no such flag")] {
                let extension = work.join("vendor/bundle").join(gem);
                fs::create_dir_all(&extension).expect("create extension dir");
                write(&extension.join("mkmf.log"), log);
            }
            write(&work.join("vendor/bundle/json/gem.build_complete"), "");
            let output = install(&template, work, bundle, 0);
            let err = String::from_utf8_lossy(&output.stderr);
            assert_eq!(err.contains("cannot find -lpq"), printed, "{err}");
            assert!(!err.contains("no such flag"), "{err}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_native_gem_sees_only_the_known_tools_and_its_failure_is_printed() {
        use std::os::unix::fs::PermissionsExt as _;

        let scratch = dx_test_scratch::tempdir("dx-bundle-install-tools-");
        let work = scratch.path();
        let machine = work.join("machine");
        for tool in ["make", "pg_config", "pkg-config"] {
            let path = machine.join(tool);
            fs::create_dir_all(&machine).expect("create the tool dir");
            write(&path, "#!/bin/sh\n");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("make executable");
        }
        for (gem, log) in [("pg", "cannot find -lpq"), ("json", "no such flag")] {
            let extension = work.join("vendor/bundle").join(gem);
            fs::create_dir_all(&extension).expect("create extension dir");
            write(&extension.join("mkmf.log"), log);
        }
        write(&work.join("vendor/bundle/json/gem.build_complete"), "");
        fs::create_dir_all(work.join("bin/private")).expect("create binstubs dir");
        write(
            &work.join("bundler.sh"),
            "for tool in make pg_config pkg-config; do command -v $tool; done > seen\nexit 5\n",
        );
        write(&work.join(exits(0)), "exit 0\n");
        write(
            &work.join("install.sh"),
            expand(&read(&env_rlocation("TEMPLATE")), 0),
        );

        let mut path = machine.into_os_string();
        path.push(":");
        path.push(std::env::var_os("PATH").expect("PATH"));
        let output = Command::new("bash")
            .args(["install.sh", "vendor/bundle", "bin/private", "bundler.sh"])
            .args(["reproducible_paths.rb", "cc_install.txt"])
            .env("PATH", path)
            .current_dir(work)
            .run_output()
            .expect("the shell must run");

        assert_eq!(output.status.code(), Some(5));
        let seen = read(&work.join("seen"));
        assert_eq!(seen.lines().count(), 1, "{seen}");
        assert!(seen.ends_with("/vendor/bundle.tools/make\n"), "{seen}");
        assert!(!work.join("vendor/bundle.tools").exists());
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(err.contains("cannot find -lpq"), "{err}");
        assert!(err.contains("native_gem"), "{err}");
        assert!(!err.contains("no such flag"), "{err}");
    }
}
