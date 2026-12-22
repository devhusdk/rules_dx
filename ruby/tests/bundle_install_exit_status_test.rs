#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, env_rlocation, read, write};
    use std::fs;
    use std::path::Path;
    use std::process::Command;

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
            .replace("{binstubs_cmd}", &format!("{shell} {}", exits(binstubs)))
    }

    fn install(template: &str, work: &Path, bundle: i32, binstubs: i32) -> Option<i32> {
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
            ("exit", "sh", &[])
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
            .run_status()
            .expect("the shell must run")
            .code()
    }

    #[test]
    fn bundle_install_reports_the_first_failure_and_removes_build_files() {
        let template = read(&env_rlocation("TEMPLATE"));
        for (bundle, binstubs, expected) in [(0, 0, 0), (7, 0, 7), (0, 9, 9), (7, 9, 7)] {
            let scratch = dx_test_scratch::tempdir("dx-bundle-install-");
            let work = scratch.path();
            assert_eq!(
                install(&template, work, bundle, binstubs),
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
}
