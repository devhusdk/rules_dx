#[cfg(test)]
mod tests {
    use core::fmt::Write as _;
    use std::collections::BTreeSet;
    use std::env;
    use std::path::{Path, PathBuf};

    use dx_testing::{Run, command_for, env_file, env_text, path_text, read, scratch_dir, write};

    const EXCLUDED: &[(&str, &str)] = &[
        (
            "exc_failwith",
            "flags ordinary code: failwith is the standard way to raise",
        ),
        (
            "mutability_check",
            "flags ordinary code: every ref, mutable field and Hashtbl",
        ),
        (
            "top_file_license",
            "ceremony: a license header on every file",
        ),
        (
            "on_offer_prologue",
            "another codebase's convention: a course-specific file layout",
        ),
        (
            "on_offer_epilogue",
            "another codebase's convention: a course-specific file layout",
        ),
    ];

    fn runfiles_root() -> PathBuf {
        let base = env::var("RUNFILES_DIR")
            .or_else(|_| env::var("TEST_SRCDIR"))
            .expect("RUNFILES_DIR or TEST_SRCDIR");
        PathBuf::from(base).join(env_text("TEST_WORKSPACE"))
    }

    fn zanuda(args: &[&str]) -> Run {
        let stdlib = env_file("STDLIB_CMI");
        let ocamllib = path_text(stdlib.parent().expect("stdlib directory"));
        let mut command = command_for(
            &env_file("ZANUDA"),
            &[("OCAMLLIB", &ocamllib), ("PATH", "")],
        )
        .expect("command");
        let _configured = command.current_dir(runfiles_root()).args(args);
        dx_testing::run_command(&mut command).expect("zanuda runs")
    }

    fn lint(list: &Path, report: &Path) -> Run {
        zanuda(&[
            "-cmt-list",
            &path_text(list),
            "-no-top_file_license",
            "-with-no_toplevel_eval",
            "-ordjsonl",
            &path_text(report),
        ])
    }

    fn rewrite_cmt(list: &Path, cmt: &str, out: &Path) {
        let text: String = read(list).lines().fold(String::new(), |mut acc, line| {
            let mut fields = line.split('\t');
            let kind = fields.next().expect("kind");
            let source = fields.next().expect("source");
            let _unused = writeln!(acc, "{kind}\t{source}\t{cmt}");
            acc
        });
        write(out, &text);
    }

    #[test]
    fn reports_version() {
        let out = zanuda(&["-version"]);
        assert!(out.status.success(), "{}", out.combined());
        assert!(
            out.stdout.split_whitespace().last().is_some_and(|token| {
                let parts: Vec<&str> = token.split('.').collect();
                parts.len() >= 2usize && parts.iter().all(|part| part.parse::<u32>().is_ok())
            }),
            "unexpected version: {}",
            out.combined()
        );
    }

    #[test]
    fn dirty_target_reports_listed_source() {
        let scratch = scratch_dir("dirty");
        let report = scratch.join("dirty.jsonl");
        let list = env_file("DIRTY_LIST");
        let out = lint(&list, &report);
        assert!(out.status.success(), "{}", out.combined());
        let findings = read(&report);
        for id in ["if_bool", "list_length_comparisons", "no_toplevel_eval"] {
            assert!(
                findings.contains(&format!("\"value\":\"{id}\"")),
                "no {id} finding:\n{findings}"
            );
        }
        let listed = read(&list)
            .lines()
            .next()
            .and_then(|line| line.split('\t').nth(1))
            .expect("listed source")
            .to_owned();
        let paths: Vec<&str> = findings
            .split("\"path\":\"")
            .skip(1)
            .map(|rest| rest.split('"').next().expect("path"))
            .collect();
        assert!(!paths.is_empty(), "no finding names a path:\n{findings}");
        for path in paths {
            assert_eq!(path, listed, "finding names {path}, want {listed}");
        }
    }

    #[test]
    fn clean_target_has_no_findings() {
        let scratch = scratch_dir("clean");
        let report = scratch.join("clean.jsonl");
        let out = lint(&env_file("CLEAN_LIST"), &report);
        assert!(out.status.success(), "{}", out.combined());
        let findings = dx_testing::read_if_present(&report).unwrap_or_default();
        assert!(findings.is_empty(), "unexpected findings:\n{findings}");
    }

    #[test]
    fn missing_cmt_fails() {
        let scratch = scratch_dir("missing");
        let list = scratch.join("missing.list");
        rewrite_cmt(&env_file("CLEAN_LIST"), "does-not-exist.cmt", &list);
        let out = lint(&list, &scratch.join("missing.jsonl"));
        assert!(!out.status.success(), "{}", out.combined());
    }

    #[test]
    fn corrupt_cmt_fails() {
        let scratch = scratch_dir("corrupt");
        let cmt = scratch.join("corrupt.cmt");
        write(&cmt, "not a cmt file\n");
        let list = scratch.join("corrupt.list");
        rewrite_cmt(&env_file("CLEAN_LIST"), &path_text(&cmt), &list);
        let out = lint(&list, &scratch.join("corrupt.jsonl"));
        assert!(!out.status.success(), "{}", out.combined());
    }

    fn config() -> BTreeSet<String> {
        let lines: Vec<String> = read(&env_file("ZANUDA_CONFIG"))
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        let set: BTreeSet<String> = lines.iter().cloned().collect();
        assert_eq!(set.len(), lines.len(), "the config lists a lint twice");
        set
    }

    fn real_lints() -> BTreeSet<String> {
        let out = zanuda(&["-help"]);
        out.combined()
            .lines()
            .filter_map(|line| line.trim().strip_prefix("-no-"))
            .filter_map(|rest| rest.split_whitespace().next())
            .filter(|id| *id != "check-filesystem")
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn config_is_every_lint_of_the_pinned_zanuda_minus_the_documented_exclusions() {
        let all = real_lints();
        assert!(!all.is_empty(), "the lint list did not parse");
        let excluded: BTreeSet<String> = EXCLUDED.iter().map(|entry| entry.0.to_owned()).collect();
        let config = config();
        assert_eq!(
            excluded.difference(&all).collect::<Vec<_>>(),
            Vec::<&String>::new(),
            "excluded lints the pinned zanuda lacks"
        );
        let want: BTreeSet<String> = all.difference(&excluded).cloned().collect();
        assert_eq!(
            want.difference(&config).collect::<Vec<_>>(),
            Vec::<&String>::new(),
            "the config misses lints"
        );
        assert_eq!(
            config.difference(&want).collect::<Vec<_>>(),
            Vec::<&String>::new(),
            "the config lists lints that are excluded or unknown"
        );
    }

    fn lint_with(
        enabled: &BTreeSet<String>,
        all: &BTreeSet<String>,
        list: &Path,
        report: &Path,
    ) -> Run {
        let off: Vec<String> = all
            .iter()
            .filter(|id| !enabled.contains(*id))
            .map(|id| format!("-no-{id}"))
            .collect();
        let mut args: Vec<&str> = vec!["-cmt-list"];
        let list_text = path_text(list);
        args.push(&list_text);
        args.extend(off.iter().map(String::as_str));
        args.push("-no-check-filesystem");
        args.push("-with-no_toplevel_eval");
        args.push("-ordjsonl");
        let report_text = path_text(report);
        args.push(&report_text);
        zanuda(&args)
    }

    #[test]
    fn config_flags_the_dirty_fixture_and_accepts_the_clean_one() {
        let all = real_lints();
        let config = config();
        let scratch = scratch_dir("config");
        for (list, flagged) in [("DIRTY_LIST", true), ("CLEAN_LIST", false)] {
            let report = scratch.join(format!("{list}.jsonl"));
            let out = lint_with(&config, &all, &env_file(list), &report);
            assert!(out.status.success(), "{}", out.combined());
            let found = dx_testing::read_if_present(&report).unwrap_or_default();
            for id in ["if_bool", "no_toplevel_eval"] {
                assert_eq!(
                    found.contains(&format!("\"value\":\"{id}\"")),
                    flagged,
                    "{list} {id}:\n{found}"
                );
            }
            if !flagged {
                assert!(found.is_empty(), "unexpected findings:\n{found}");
            }
        }
    }
}
