#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, env_text, read_text, rlocation, scratch_dir, write_text};
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    fn expand(template: &str, ruby: &str, binstubs: &str) -> String {
        let steps = [
            ("{env}", ""),
            ("{bundle_path}", "bundle"),
            ("{reproducible_paths}", "reproducible_paths.rb"),
            ("{ruby_path} {bundler_exe}", ruby),
            ("{extra_args}", ""),
            ("{binstubs_cmd}", binstubs),
        ];
        let mut out = String::new();
        for line in template.lines() {
            let mut line = line.to_owned();
            for (from, to) in steps {
                line = if from == "{bundle_path}" {
                    line.replace(from, to)
                } else {
                    line.replacen(from, to, 1)
                };
            }
            out.push_str(&line);
            out.push('\n');
        }
        out
    }

    fn install(work: &Path) -> bool {
        Command::new("sh")
            .arg("install.sh")
            .current_dir(work)
            .run_status()
            .expect("sh must run")
            .success()
    }

    fn render(template: &str, work: &Path, ruby: &str, binstubs: &str) -> bool {
        let _unused = fs::remove_dir_all(work);
        fs::create_dir_all(work.join("bundle")).expect("create bundle dir");
        write_text(&work.join("install.sh"), &expand(template, ruby, binstubs));
        install(work)
    }

    #[test]
    fn bundle_install_propagates_exit_status() {
        let template_path = rlocation(&env_text("TEMPLATE")).expect("template runfile");
        let template = read_text(&template_path);
        let work = scratch_dir("work");

        assert!(
            render(&template, &work, "true", "true"),
            "a successful install failed"
        );
        assert!(
            !render(&template, &work, "false", "true"),
            "a failed install exited 0"
        );
        assert!(
            !render(&template, &work, "true", "false"),
            "failed binstubs exited 0"
        );

        assert!(render(&template, &work, "true", "true"), "render failed");
        fs::create_dir_all(work.join("bundle/gem")).expect("create gem dir");
        write_text(&work.join("bundle/gem/gem_make.out"), "");
        assert!(install(&work), "rerun failed");
        assert!(
            !work.join("bundle/gem/gem_make.out").exists(),
            "gem_make.out was kept"
        );
    }
}
