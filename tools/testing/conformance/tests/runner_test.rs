#[cfg(test)]
mod runfiles_manifest;

#[cfg(test)]
mod tests {
    use super::runfiles_manifest::{launcher_stem, manifest_file};
    use core::fmt::Write as _;
    use dx_os_sys_core::fs::{is_link, link_entry};
    use dx_testing::Run;
    use quick_junit::{NonSuccessKind, Report, TestCaseStatus};
    use std::{
        env,
        ffi::OsString,
        fs,
        io::ErrorKind,
        path::{Path, PathBuf},
        process::Command,
    };

    const COVERAGE_VARS: [&str; 9] = [
        "COVERAGE",
        "COVERAGE_DIR",
        "COVERAGE_MANIFEST",
        "COVERAGE_OUTPUT_FILE",
        "GCOV_PREFIX",
        "JAVA_COVERAGE_FILE",
        "LCOV_MERGER",
        "LLVM_PROFILE_FILE",
        "SPLIT_COVERAGE_POST_PROCESSING",
    ];

    struct Case {
        envs: Vec<(String, String)>,
        manifest: String,
        raw: PathBuf,
        runfiles: String,
        script: Vec<String>,
        subject: PathBuf,
        tmp: PathBuf,
        workdir: PathBuf,
    }

    struct Listing {
        coverage_manifest: String,
        key: String,
        path: PathBuf,
        vars: Vec<(String, String)>,
    }

    fn assert_exit(run: &Run, message: &str) {
        assert_eq!(
            run.status.code(),
            Some(0i32),
            "{message}:\n{}",
            run.combined()
        );
    }

    fn assert_lock_check() {
        let depcheck = lock_input("DX_CONFORMANCE_DEPCHECK");
        let ecosystem = env::var("DX_CONFORMANCE_ECOSYSTEM").expect("ecosystem");
        let package = env::var("DX_CONFORMANCE_PACKAGE").expect("package");
        let source_manifest = lock_input("DX_CONFORMANCE_MANIFEST");
        let source_lock = lock_input("DX_CONFORMANCE_LOCK");
        let tmp = tmp_dir();
        let staged = |source: &Path, dir: &str| {
            stage_lock(&source_manifest, source, &source_lock, &tmp.join(dir))
        };
        let (fresh_manifest, fresh_lock) = staged(&source_lock, "fresh");
        let fresh = run_consistency(&depcheck, &ecosystem, &fresh_manifest, &fresh_lock);
        assert!(
            fresh.status.success(),
            "lock check rejected the lockfile:\n{}",
            fresh.combined()
        );
        let (stale_manifest, stale_lock) = staged(&lock_input("DX_CONFORMANCE_STALE"), "stale");
        let stale = run_consistency(&depcheck, &ecosystem, &stale_manifest, &stale_lock);
        assert!(
            !stale.status.success(),
            "lock check accepted the stale lockfile:\n{}",
            stale.combined()
        );
        let line = format!("missing lock entry for '{package}'");
        assert!(
            stale.combined().contains(&line),
            "missing {line:?} in:\n{}",
            stale.combined()
        );
    }

    fn assert_stdout(run: &Run, text: &str, message: &str) {
        assert_eq!(stdout_text(run), text, "{message}");
    }

    fn borrowed(envs: &[(String, String)]) -> Vec<(&str, &str)> {
        envs.iter()
            .map(|entry| (entry.0.as_str(), entry.1.as_str()))
            .collect()
    }

    fn check_coverage(case: &Case, run: &Run, mode: &str, text: &str) {
        assert_exit(run, "coverage subject failed");
        if let Some((collector, words)) = case.script.split_first() {
            let args: Vec<&str> = words.iter().map(String::as_str).collect();
            let collector_envs: Vec<(&str, &str)> = borrowed(&case.envs)
                .into_iter()
                .map(|entry| {
                    if entry.0 == "ROOT" {
                        (entry.0, case.runfiles.as_str())
                    } else {
                        entry
                    }
                })
                .collect();
            let collected = run_isolated(Path::new(collector), &args, &collector_envs);
            assert!(
                collected.status.success(),
                "collector failed:\n{}",
                collected.combined()
            );
        }
        let report = collect_report(case).replace('\\', "/");
        let source = format!("/{text}");
        let manifest =
            fs::read_to_string(&case.manifest).expect("coverage manifest must be readable");
        if mode == "coverage_off" {
            assert_eq!(
                hits(&report, &source),
                0u64,
                "{text} reported hits without collect_code_coverage:\n{report}"
            );
            return;
        }
        assert!(
            sources(&report)
                .iter()
                .any(|name| name.ends_with(&source) && manifest.lines().any(|line| line == *name)),
            "no SF: for {text} with a path of the coverage manifest in:\n{report}\nmanifest:\n{manifest}\noutput of the subject:\n{}",
            run.combined()
        );
        assert!(
            hits(&report, &source) > 0u64,
            "no covered lines in {text}:\n{report}"
        );
        let missed = misses(&report, &source);
        let uncovered = env::var("DX_CONFORMANCE_UNCOVERED").unwrap_or_default();
        let expected: Vec<&str> = uncovered.split_whitespace().collect();
        assert_eq!(
            missed, expected,
            "lines of {text} that never ran:\n{report}"
        );
    }

    fn check_runfiles(case: &Case, run: &Run, args: &[&str], text: &str) {
        assert_exit(run, "runfiles directory run failed");
        assert_stdout(run, text, "unexpected output with a runfiles directory");
        let manifest = manifest_file(&case.runfiles, &case.tmp)
            .to_string_lossy()
            .into_owned();
        let mut command = subject_command(case);
        let _configured = command
            .env_remove("RUNFILES_DIR")
            .env_remove("TEST_SRCDIR")
            .env("RUNFILES_MANIFEST_ONLY", "1")
            .env("RUNFILES_MANIFEST_FILE", manifest.as_str())
            .args(args);
        let only = dx_testing::run_command(&mut command).expect("subject must execute");
        let passed = only.status.code() == Some(0i32) && stdout_text(&only) == text;
        let tree_only = env::var("DX_CONFORMANCE_TREE_ONLY").ok();
        if let Err(message) = manifest_only_verdict(tree_only.as_deref(), passed) {
            panic!("{message}:\n{}", only.combined());
        }
    }

    fn collect_report(case: &Case) -> String {
        fs::read_dir(&case.raw)
            .expect("coverage dir must be readable")
            .map(|entry| entry.expect("coverage dir entry must be readable").path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "dat"))
            .map(|path| fs::read_to_string(path).expect("coverage report must be text"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn collector_command(value: &str) -> Vec<String> {
        value.split(' ').map(collector_path).collect()
    }

    #[test]
    fn collector_command_separates_the_program_from_its_arguments() {
        assert_eq!(
            collector_command("/abs/dx collect_native"),
            ["/abs/dx", "collect_native"]
        );
    }

    fn collector_path(value: &str) -> String {
        collector_rlocation(value)
            .and_then(|rest| dx_testing::rlocation(&rest).ok())
            .map_or_else(
                || value.to_owned(),
                |path| path.to_string_lossy().into_owned(),
            )
    }

    fn collector_rlocation(value: &str) -> Option<String> {
        if let Some(rest) = value.strip_prefix("external/") {
            return Some(rest.to_owned());
        }
        let rest = value
            .strip_prefix("bazel-out/")?
            .splitn(3usize, '/')
            .nth(2usize)?;
        Some(
            rest.strip_prefix("external/")
                .map_or_else(|| format!("_main/{rest}"), str::to_owned),
        )
    }

    #[test]
    fn collector_rlocation_maps_exec_paths() {
        assert_eq!(
            collector_rlocation("external/llvm+/bin/llvm-cov").as_deref(),
            Some("llvm+/bin/llvm-cov")
        );
        assert_eq!(
            collector_rlocation("bazel-out/k8-fastbuild/bin/tools/collect").as_deref(),
            Some("_main/tools/collect")
        );
        assert_eq!(
            collector_rlocation(
                "bazel-out/darwin_arm64-fastbuild-exec/bin/external/apple_support+/crosstool/llvm-cov"
            )
            .as_deref(),
            Some("apple_support+/crosstool/llvm-cov")
        );
        assert_eq!(collector_rlocation("/abs/llvm-cov"), None);
    }

    fn case_placeholder() -> String {
        format!("{{{}}}", "case")
    }

    fn da_lines<'report>(report: &'report str, source: &str) -> Vec<(&'report str, u64)> {
        let mut inside = false;
        let mut found = Vec::new();
        for line in report.lines() {
            if let Some(name) = line.strip_prefix("SF:") {
                inside = name.ends_with(source);
                continue;
            }
            if !inside {
                continue;
            }
            let Some(count) = line.strip_prefix("DA:") else {
                continue;
            };
            let mut fields = count.split(',');
            let number = fields.next().unwrap_or_default();
            let hit = fields
                .next()
                .and_then(|hit| hit.parse::<u64>().ok())
                .unwrap_or(0u64);
            found.push((number, hit));
        }
        found
    }

    fn failure_line(pattern: &str, case: &str) -> String {
        pattern.replace(&case_placeholder(), case)
    }

    #[test]
    fn failure_line_substitutes_case() {
        assert_eq!(
            failure_line("--- FAIL: {case}", "TestFailingCase"),
            "--- FAIL: TestFailingCase"
        );
        assert_eq!(
            failure_line("test {case} ... FAILED", "failing_case"),
            "test failing_case ... FAILED"
        );
    }

    fn has_extension(name: &str, extension: &str) -> bool {
        name.rsplit_once('.')
            .is_some_and(|split| split.1 == extension)
    }

    fn hits(report: &str, source: &str) -> u64 {
        da_lines(report, source)
            .iter()
            .fold(0u64, |total, entry| total.saturating_add(entry.1))
    }

    fn isolated_command(bin: &Path, envs: &[(&str, &str)]) -> Command {
        let mut command = dx_testing::command_for(bin, envs).expect("command");
        for name in COVERAGE_VARS {
            if !envs.iter().any(|entry| entry.0 == name) {
                let _removed = command.env_remove(name);
            }
        }
        command
    }

    #[test]
    fn isolated_command_keeps_only_the_coverage_vars_of_the_case() {
        let own = env::current_exe().expect("test binary must have a path");
        let command = isolated_command(&own, &[("COVERAGE", "1")]);
        let vars: Vec<(String, Option<String>)> = command
            .get_envs()
            .filter(|entry| COVERAGE_VARS.iter().any(|name| entry.0 == *name))
            .map(|entry| {
                (
                    entry.0.to_string_lossy().into_owned(),
                    entry.1.map(|value| value.to_string_lossy().into_owned()),
                )
            })
            .collect();
        for name in COVERAGE_VARS {
            let expected = (name == "COVERAGE").then(|| "1".to_owned());
            assert!(
                vars.contains(&(name.to_owned(), expected.clone())),
                "{name} must be {expected:?} in {vars:?}"
            );
        }
    }

    fn reported_cases(path: &Path) -> String {
        let xml = fs::read_to_string(path).expect("subject must write its report");
        let report = Report::deserialize_from_str(&xml).expect("report must parse");
        let mut lines: Vec<String> = report
            .test_suites
            .iter()
            .flat_map(|suite| &suite.test_cases)
            .map(|case| {
                let (status, message) = match &case.status {
                    TestCaseStatus::Success { .. } => ("passed", None),
                    TestCaseStatus::NonSuccess {
                        kind: NonSuccessKind::Failure,
                        message,
                        ..
                    } => ("failure", message.as_ref()),
                    TestCaseStatus::NonSuccess {
                        kind: NonSuccessKind::Error,
                        message,
                        ..
                    } => ("error", message.as_ref()),
                    TestCaseStatus::Skipped { message, .. } => ("skipped", message.as_ref()),
                };
                let class = case.classname.as_ref().map_or("", |name| name.as_str());
                let message = message.map_or("", |text| text.as_str());
                format!("{class}#{} {status} {message}", case.name.as_str())
                    .trim_end()
                    .to_owned()
            })
            .collect();
        lines.sort();
        lines.join("\n")
    }

    fn run_isolated(bin: &Path, args: &[&str], envs: &[(&str, &str)]) -> Run {
        dx_testing::run_command(isolated_command(bin, envs).args(args))
            .unwrap_or_else(|error| panic!("{} must execute: {error}", bin.display()))
    }

    fn subject_command(case: &Case) -> Command {
        let mut command = isolated_command(&case.subject, &borrowed(&case.envs));
        let _configured = command.current_dir(&case.workdir);
        command
    }

    fn run_subject(case: &Case, args: &[&str]) -> Run {
        dx_testing::run_command(subject_command(case).args(args))
            .unwrap_or_else(|error| panic!("{} must execute: {error}", case.subject.display()))
    }

    fn list_subject(key: &str) -> Listing {
        let mut coverage_manifest = String::new();
        let mut subject = None;
        let mut subject_key = String::new();
        let mut vars = Vec::new();
        for entry in key.split(' ').filter(|entry| !entry.is_empty()) {
            let path = dx_testing::rlocation(entry).expect("subject must resolve from runfiles");
            if has_extension(entry, "coverage_manifest") {
                coverage_manifest = path.to_string_lossy().into_owned();
            } else if has_extension(entry, "env") {
                let text = fs::read_to_string(&path).expect("subject env must be readable");
                for line in text.lines() {
                    if let Some((name, value)) = line.split_once('=') {
                        vars.push((name.to_owned(), value.to_owned()));
                    }
                }
            } else {
                subject = Some(path);
                subject_key = entry.to_owned();
            }
        }
        Listing {
            coverage_manifest,
            key: subject_key,
            path: subject.expect("subject must list an executable"),
            vars,
        }
    }

    fn lock_input(name: &str) -> PathBuf {
        let key = env::var(name).unwrap_or_else(|_| panic!("{name} must be set"));
        dx_testing::rlocation(&key).expect("lock input must resolve from runfiles")
    }

    fn manifest_only_verdict(tree_only: Option<&str>, passed: bool) -> Result<(), String> {
        match (tree_only, passed) {
            (None, false) => {
                Err("manifest-only run failed or printed unexpected output".to_owned())
            }
            (Some(reason), true) => Err(format!(
                "manifest-only run now passes; drop tree_only ({reason})"
            )),
            _ => Ok(()),
        }
    }

    #[test]
    fn manifest_only_verdict_honours_tree_only() {
        assert_eq!(manifest_only_verdict(None, true), Ok(()));
        assert!(manifest_only_verdict(None, false).is_err());
        assert_eq!(manifest_only_verdict(Some("why"), false), Ok(()));
        assert_eq!(
            manifest_only_verdict(Some("why"), true),
            Err("manifest-only run now passes; drop tree_only (why)".to_owned())
        );
    }

    fn manifest_source(
        env_manifest: Option<String>,
        runfiles_dir: &str,
        srcdir: &str,
    ) -> Option<PathBuf> {
        let from_dirs = [runfiles_dir, srcdir]
            .into_iter()
            .filter(|dir| !dir.is_empty())
            .map(|dir| Path::new(dir).join("MANIFEST"));
        env_manifest
            .into_iter()
            .map(PathBuf::from)
            .chain(from_dirs)
            .find(|path| path.is_file())
    }

    #[test]
    fn manifest_source_falls_back_to_runfiles_dir() {
        let tree = tmp_dir().join("manifest_source").join("tree");
        fs::create_dir_all(&tree).expect("tree must be creatable");
        fs::write(tree.join("MANIFEST"), "_main/a /x/a\n").expect("MANIFEST must write");
        let tree_text = tree.to_str().expect("tree must be utf-8");
        let missing = tmp_dir().join("manifest_source").join("missing");
        let missing_text = missing.to_str().expect("missing must be utf-8");
        let expected = Some(tree.join("MANIFEST"));
        assert_eq!(manifest_source(None, tree_text, missing_text), expected);
        assert_eq!(manifest_source(None, missing_text, tree_text), expected);
        assert_eq!(manifest_source(None, missing_text, missing_text), None);
        assert_eq!(manifest_source(None, "", ""), None);
    }

    fn mirror_runfiles(staged: &Path) {
        let Ok(tree) = env::var("RUNFILES_DIR") else {
            return;
        };
        for suffix in [
            ".runfiles",
            "_upstream.runfiles",
            "_upstream_upstream.runfiles",
        ] {
            let mirror = with_suffix(staged, suffix);
            fs::create_dir_all(&mirror).expect("runfiles mirror must be creatable");
            mirror_dir(Path::new(&tree), &mirror);
        }
    }

    // Why: programs see through a junction where Bazel makes a directory, and then name one file by two paths.
    fn mirror_dir(tree: &Path, mirror: &Path) {
        for entry in fs::read_dir(tree).expect("runfiles must be readable") {
            let source = entry.expect("runfiles entry must be readable").path();
            let dest = mirror.join(source.file_name().expect("runfiles entry must have a name"));
            if cfg!(windows) && source.is_dir() && !is_link(&source) {
                fs::create_dir_all(&dest).expect("runfiles dir must be creatable");
                mirror_dir(&source, &dest);
            } else {
                link_entry(&source, &dest).expect("runfiles entry must link");
            }
        }
    }

    fn misses(report: &str, source: &str) -> Vec<String> {
        da_lines(report, source)
            .iter()
            .filter(|entry| entry.1 == 0u64)
            .map(|entry| entry.0.to_owned())
            .collect()
    }

    fn prepare(mode: &str, key: &str) -> Case {
        let listing = list_subject(key);
        let tmp = tmp_dir();
        let collecting = mode == "coverage" || mode == "coverage_off";
        let subject = stage(
            &listing.path,
            &listing.key,
            &tmp,
            cfg!(unix) || mode == "runfiles" || collecting,
        );
        let mirror = with_suffix(&subject, ".runfiles");
        let (srcdir, runfiles, workdir) = if cfg!(windows) && mirror.is_dir() {
            let tree = mirror.to_string_lossy().into_owned();
            (tree.clone(), tree, mirror.join("_main"))
        } else {
            let srcdir = env::var("TEST_SRCDIR").unwrap_or_default();
            let runfiles = env::var("RUNFILES_DIR").unwrap_or_else(|_| srcdir.clone());
            let workdir = env::current_dir().expect("working directory must be readable");
            (srcdir, runfiles, workdir)
        };
        let cov = tmp.join("cov");
        let raw = cov.join("raw");
        let mut envs = vec![
            var("TEST_TMPDIR", &tmp.to_string_lossy()),
            var("TEST_SRCDIR", &srcdir),
            var("RUNFILES_DIR", &runfiles),
        ];
        if collecting {
            fs::create_dir_all(&raw).expect("coverage dir must be creatable");
            envs.push(var("COVERAGE", "1"));
            envs.push(var("COVERAGE_DIR", &raw.to_string_lossy()));
            envs.push(var(
                "COVERAGE_OUTPUT_FILE",
                &cov.join("coverage.dat").to_string_lossy(),
            ));
            envs.push(var("COVERAGE_MANIFEST", &listing.coverage_manifest));
            envs.push(var("LCOV_MERGER", "lcov_merger"));
            envs.push(var("SPLIT_COVERAGE_POST_PROCESSING", "0"));
            envs.push(var(
                "JAVA_COVERAGE_FILE",
                &raw.join("jvcov.dat").to_string_lossy(),
            ));
            envs.push(var("TEST_WORKSPACE", "_main"));
        }
        let mut script = Vec::new();
        for (name, value) in listing.vars {
            let resolved = if collecting && name == "CC_CODE_COVERAGE_SCRIPT" {
                script = collector_command(&value);
                script.join(" ")
            } else if collecting {
                collector_path(&value)
            } else {
                value
            };
            envs.push((name, resolved));
        }
        if collecting {
            let source_root = Path::new(&runfiles).join("_main");
            envs.push(var("ROOT", &source_root.to_string_lossy()));
        }
        if !script.is_empty() {
            let profile = raw.join("%h-%p-%m.profraw");
            let binary = listing.key.split_once('/').map_or("", |split| split.1);
            envs.push(var("LLVM_PROFILE_FILE", &profile.to_string_lossy()));
            envs.push(var("GCOV_PREFIX", &raw.to_string_lossy()));
            envs.push(var("TEST_BINARY", binary));
        }
        Case {
            envs,
            manifest: listing.coverage_manifest,
            raw,
            runfiles,
            script,
            subject,
            tmp,
            workdir,
        }
    }

    fn check_early_exit(mut case: Case, args: &[&str], text: &str) {
        let premature_exit = case.tmp.join("exited_prematurely");
        case.envs.push(var(
            "TEST_PREMATURE_EXIT_FILE",
            &premature_exit.to_string_lossy(),
        ));
        let ran = run_subject(&case, args);
        assert!(
            ran.status.success() && !premature_exit.exists(),
            "the subject must pass when it does not exit early:\n{}",
            ran.combined()
        );
        case.envs.push(var("EXIT_EARLY", "1"));
        let exited = run_subject(&case, args);
        assert!(
            !exited.status.success() || premature_exit.exists(),
            "a subject that exits with 0 before its tests ended passed:\n{}",
            exited.combined()
        );
        assert!(
            exited.combined().contains(text),
            "missing {text:?} in:\n{}",
            exited.combined()
        );
    }

    fn run_consistency(depcheck: &Path, ecosystem: &str, manifest: &Path, lock: &Path) -> Run {
        let manifest_text = manifest.to_string_lossy();
        let lock_text = lock.to_string_lossy();
        let args = [
            "consistency",
            "--ecosystem",
            ecosystem,
            "--manifest",
            &manifest_text,
            "--lock",
            &lock_text,
        ];
        dx_testing::run(depcheck, &args, &[]).expect("depcheck must execute")
    }

    fn sources(report: &str) -> Vec<&str> {
        report
            .lines()
            .filter_map(|line| line.strip_prefix("SF:"))
            .collect()
    }

    fn config_name(subject: &Path) -> OsString {
        let built = fs::canonicalize(subject).expect("subject must resolve");
        built
            .iter()
            .skip_while(|part| *part != "bazel-out")
            .nth(1)
            .map_or_else(|| "subject".into(), ToOwned::to_owned)
    }

    // Why: a launcher finds the files of its build by the `bazel-out/<config>/bin` in its own path.
    fn stage(subject: &Path, key: &str, tmp: &Path, mirror: bool) -> PathBuf {
        let config = tmp.join("bazel-out").join(config_name(subject));
        let dir = config.join("bin");
        fs::create_dir_all(&dir).expect("stage dir must be creatable");
        let staged = dir.join(subject.file_name().expect("subject must have a name"));
        let launcher = launcher_stem(key);
        let descriptor = dx_testing::rlocation(&format!("{launcher}.launch"))
            .or_else(|_| dx_testing::rlocation(&format!("{launcher}_upstream.launch")));
        let name = staged
            .file_name()
            .and_then(|file| file.to_str())
            .expect("staged subject must have a name")
            .to_owned();
        let stem = launcher_stem(&name).to_owned();
        if let Ok(found) = descriptor {
            let _launch =
                fs::copy(&found, dir.join(format!("{stem}.launch"))).expect("descriptor must copy");
        }
        dx_testing::copy_executable(subject, &staged);
        stage_siblings(subject, &dir, &stem);
        stage_bundle_frameworks(subject, &config);
        if mirror {
            mirror_runfiles(&staged);
        }
        stage_manifest(&staged);
        staged
    }

    // Why: the binary of a macOS bundle loads its libraries from `../Frameworks`, and the subject is a link into the bundle.
    fn stage_bundle_frameworks(subject: &Path, config: &Path) {
        let binary = fs::canonicalize(subject).expect("subject must resolve");
        let Some(contents) = binary
            .parent()
            .filter(|dir| dir.ends_with("Contents/MacOS"))
            .and_then(Path::parent)
        else {
            return;
        };
        let frameworks = contents.join("Frameworks");
        if frameworks.is_dir() {
            link_entry(&frameworks, &config.join("Frameworks")).expect("frameworks must link");
        }
    }

    #[test]
    fn stage_copies_every_file_of_a_siblings_dir() {
        let root = tmp_dir().join("stage_siblings");
        let siblings = root.join("tool.siblings");
        fs::create_dir_all(&siblings).expect("siblings dir must create");
        fs::write(siblings.join("tool.exe"), "exe").expect("subject must write");
        fs::write(siblings.join("runtime.dll"), "dll").expect("sibling must write");
        let staged = stage(
            &siblings.join("tool.exe"),
            "_main/pkg/tool.exe",
            &root.join("out"),
            cfg!(unix),
        );
        let dir = staged.parent().expect("staged subject must have a dir");
        assert_eq!(
            fs::read_to_string(dir.join("runtime.dll")).expect("sibling must stage"),
            "dll"
        );
    }

    #[test]
    fn stage_copies_the_dlls_beside_an_exe() {
        let root = tmp_dir().join("stage_dlls");
        let pkg = root.join("pkg");
        fs::create_dir_all(&pkg).expect("package dir must create");
        fs::write(pkg.join("tool.exe"), "exe").expect("subject must write");
        fs::write(pkg.join("other.exe"), "other").expect("other subject must write");
        fs::write(pkg.join("runtime.dll"), "dll").expect("dll must write");
        let staged = stage(
            &pkg.join("tool.exe"),
            "_main/pkg/tool.exe",
            &root.join("out"),
            false,
        );
        let dir = staged.parent().expect("staged subject must have a dir");
        assert_eq!(
            fs::read_to_string(dir.join("runtime.dll")).expect("dll must stage"),
            "dll"
        );
        assert!(!dir.join("other.exe").exists());
    }

    #[test]
    fn stage_ignores_runfiles_built_beside_the_subject() {
        let root = tmp_dir().join("stage_built_runfiles");
        let pkg = root.join("pkg");
        fs::create_dir_all(pkg.join("tool.exe.runfiles")).expect("runfiles must create");
        fs::write(pkg.join("tool.exe"), "exe").expect("subject must write");
        fs::write(pkg.join("tool.exe.runfiles_manifest"), "built").expect("manifest must write");
        let out = root.join("out");
        let staged = stage(&pkg.join("tool.exe"), "_main/pkg/tool.exe", &out, false);
        assert_eq!(staged, out.join("bazel-out/subject/bin").join("tool.exe"));
        assert!(!with_suffix(&staged, ".runfiles").exists());
        match fs::read_to_string(with_suffix(&staged, ".runfiles_manifest")) {
            Ok(manifest) => assert_ne!(manifest, "built"),
            Err(error) => assert_eq!(error.kind(), ErrorKind::NotFound, "{error}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn stage_keeps_the_frameworks_of_a_bundle_loadable() {
        let root = tmp_dir().join("stage_bundle");
        let pkg = root.join("pkg");
        let contents = pkg.join("tool_upstream.xctest").join("Contents");
        fs::create_dir_all(contents.join("MacOS")).expect("bundle must create");
        fs::create_dir_all(contents.join("Frameworks")).expect("frameworks must create");
        let binary = contents.join("MacOS").join("tool_upstream");
        fs::write(&binary, "bin").expect("subject must write");
        fs::write(contents.join("Frameworks").join("libTesting.dylib"), "lib")
            .expect("library must write");
        link_entry(&binary, &pkg.join("tool")).expect("subject must link");
        let staged = stage(
            &pkg.join("tool"),
            "_main/pkg/tool",
            &root.join("out"),
            false,
        );
        let dir = staged.parent().expect("staged subject must have a dir");
        assert_eq!(
            fs::read_to_string(dir.join("../Frameworks/libTesting.dylib"))
                .expect("library must load from the staged subject"),
            "lib"
        );
    }

    #[cfg(unix)]
    #[test]
    fn stage_links_a_dir_named_after_the_subject() {
        let root = tmp_dir().join("stage_beside_dir");
        let pkg = root.join("pkg");
        let frameworks = pkg.join("tool_qt_frameworks").join("QtCore.framework");
        fs::create_dir_all(&frameworks).expect("frameworks dir must create");
        fs::write(frameworks.join("QtCore"), "lib").expect("framework must write");
        fs::create_dir_all(pkg.join("tool_upstream.runfiles")).expect("runfiles must create");
        fs::create_dir_all(pkg.join("other_qt_frameworks")).expect("other dir must create");
        fs::write(pkg.join("tool"), "bin").expect("subject must write");
        let staged = stage(
            &pkg.join("tool"),
            "_main/pkg/tool",
            &root.join("out"),
            false,
        );
        let dir = staged.parent().expect("staged subject must have a dir");
        assert_eq!(
            fs::read_to_string(dir.join("tool_qt_frameworks/QtCore.framework/QtCore"))
                .expect("frameworks dir must stage"),
            "lib"
        );
        assert!(!dir.join("tool_upstream.runfiles").exists());
        assert!(!dir.join("other_qt_frameworks").exists());
    }

    fn stage_lock(manifest: &Path, source: &Path, lock: &Path, dir: &Path) -> (PathBuf, PathBuf) {
        fs::create_dir_all(dir).expect("lock stage dir must create");
        let name_of = |path: &Path| {
            path.file_name()
                .expect("lock input must name a file")
                .to_owned()
        };
        let staged = (dir.join(name_of(manifest)), dir.join(name_of(lock)));
        let _manifest = fs::copy(manifest, &staged.0).expect("manifest must stage");
        let _lock = fs::copy(source, &staged.1).expect("lock must stage");
        staged
    }

    #[test]
    fn stage_lock_puts_stale_lock_beside_manifest_under_lock_name() {
        let root = tmp_dir().join("stage_lock_case");
        let (src, other) = (root.join("src"), root.join("other"));
        fs::create_dir_all(&src).expect("src must create");
        fs::create_dir_all(&other).expect("other must create");
        fs::write(src.join("package.json"), "{}").expect("manifest must write");
        fs::write(src.join("pnpm-lock.yaml"), "fresh").expect("lock must write");
        fs::write(other.join("pnpm-lock.stale.yaml"), "stale").expect("stale must write");
        let dir = root.join("staged");
        let (manifest, lock) = stage_lock(
            &src.join("package.json"),
            &other.join("pnpm-lock.stale.yaml"),
            &src.join("pnpm-lock.yaml"),
            &dir,
        );
        assert_eq!(manifest, dir.join("package.json"));
        assert_eq!(lock, dir.join("pnpm-lock.yaml"));
        assert_eq!(
            fs::read_to_string(&manifest).expect("manifest must read"),
            "{}"
        );
        assert_eq!(fs::read_to_string(&lock).expect("lock must read"), "stale");
    }

    fn stage_manifest(staged: &Path) {
        let tree = env::var("RUNFILES_DIR").unwrap_or_default();
        let linked = cfg!(unix) && Path::new(&tree).join("_main").is_dir();
        let source = if linked {
            None
        } else {
            manifest_source(
                env::var("RUNFILES_MANIFEST_FILE").ok(),
                &tree,
                &env::var("TEST_SRCDIR").unwrap_or_default(),
            )
        };
        let staged_manifest = with_suffix(staged, ".runfiles_manifest");
        match source {
            Some(found) => {
                let text = fs::read_to_string(&found).expect("manifest must read");
                fs::write(
                    &staged_manifest,
                    tree_rooted_manifest(&text, Path::new(&tree)),
                )
                .expect("manifest must be writable");
            }
            None if !linked && Path::new(&tree).is_dir() => {
                fs::write(&staged_manifest, tree_manifest(Path::new(&tree)))
                    .expect("manifest must be writable");
            }
            None => {}
        }
    }

    fn stage_siblings(subject: &Path, dir: &Path, stem: &str) {
        let sibling_dir = subject
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|parent| parent.to_str())
            .is_some_and(|parent| has_extension(parent, "siblings"));
        let loads_dlls = subject.extension().is_some_and(|found| found == "exe");
        let parent = subject.parent().expect("subject has a parent");
        let siblings = fs::read_dir(parent)
            .unwrap_or_else(|error| panic!("read {}: {error}", parent.display()));
        for sibling in siblings.flatten() {
            let file_name = sibling.file_name();
            let Some(file) = file_name.to_str() else {
                continue;
            };
            if has_extension(file, "runfiles") || has_extension(file, "runfiles_manifest") {
                continue;
            }
            let wanted = file.starts_with(&format!("{stem}."))
                || (sibling_dir && sibling.path().is_file())
                || (loads_dlls && has_extension(file, "dll"));
            if wanted && !dir.join(file).exists() {
                let _sibling = fs::copy(sibling.path(), dir.join(file)).expect("sibling must copy");
            }
            let beside_dir =
                cfg!(unix) && sibling.path().is_dir() && file.starts_with(&format!("{stem}_"));
            if beside_dir && !dir.join(file).exists() {
                link_entry(&sibling.path(), &dir.join(file)).expect("sibling dir must link");
            }
        }
    }

    fn stdout_text(run: &Run) -> String {
        run.stdout
            .replace("\r\n", "\n")
            .trim_end_matches('\n')
            .to_owned()
    }

    #[test]
    #[ignore = "conformance case"]
    fn conformance_case() {
        let mode = env::var("DX_CONFORMANCE_MODE").expect("DX_CONFORMANCE_MODE must be set");
        let key = env::var("DX_CONFORMANCE_SUBJECT").expect("DX_CONFORMANCE_SUBJECT must be set");
        let text = env::var("DX_CONFORMANCE_TEXT").unwrap_or_default();
        let pattern = env::var("DX_CONFORMANCE_PATTERN").unwrap_or_else(|_| case_placeholder());
        if mode == "lock" && key.is_empty() {
            assert_lock_check();
            return;
        }
        if ["lint", "lint_error", "format", "format_error"].contains(&mode.as_str()) {
            if let Err(error) = conformance_quality::check(&mode, &key, &text) {
                panic!("{error}");
            }
            return;
        }
        let mut case = prepare(&mode, &key);
        let report = case.tmp.join("test.xml");
        case.envs
            .push(var("XML_OUTPUT_FILE", &report.to_string_lossy()));
        let owned_args: Vec<String> = env::var("DX_CONFORMANCE_ARGS")
            .map(|args| args.split(' ').map(str::to_owned).collect())
            .unwrap_or_default();
        let args: Vec<&str> = owned_args.iter().map(String::as_str).collect();
        if mode == "early_exit" {
            check_early_exit(case, &args, &text);
            return;
        }
        let run = run_subject(&case, &args);
        match mode.as_str() {
            "build" => {
                assert_exit(
                    &run,
                    &format!("unexpected exit code for {}", case.subject.display()),
                );
                assert_stdout(&run, &text, "unexpected output");
            }
            "pass" => assert_exit(&run, "passing subject failed"),
            "coverage" | "coverage_off" => check_coverage(&case, &run, &mode, &text),
            "lock" => {
                assert_exit(&run, "lock subject failed");
                assert_stdout(&run, &text, "unexpected output");
                assert_lock_check();
            }
            "runfiles" => check_runfiles(&case, &run, &args, &text),
            "fail" => {
                assert!(
                    !run.status.success(),
                    "failing subject passed:\n{}",
                    run.combined()
                );
                let line = failure_line(&pattern, &text);
                assert!(
                    run.combined().contains(&line),
                    "missing {line:?} in:\n{}",
                    run.combined()
                );
                if let Ok(cases) = env::var("DX_CONFORMANCE_CASES") {
                    assert_eq!(reported_cases(&report), cases, "{}", run.combined());
                }
            }
            other => panic!("unknown DX_CONFORMANCE_MODE {other}"),
        }
    }

    #[test]
    fn case_filter_names_conformance_case() {
        let filter =
            env::var("DX_CONFORMANCE_CASE_FILTER").expect("DX_CONFORMANCE_CASE_FILTER must be set");
        let crate_name = module_path!().split("::").next().unwrap_or_default();
        let path = std::any::type_name_of_val(&conformance_case);
        assert_eq!(
            path.strip_prefix(crate_name)
                .and_then(|rest| rest.strip_prefix("::")),
            Some(filter.as_str())
        );
    }

    fn tmp_dir() -> PathBuf {
        env::var("TEST_TMPDIR")
            .expect("TEST_TMPDIR must be set")
            .into()
    }

    fn tree_manifest(root: &Path) -> String {
        let mut lines = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(&dir)
                .expect("runfiles must be readable")
                .flatten()
            {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                let Ok(relative) = path.strip_prefix(root) else {
                    continue;
                };
                let key: Vec<_> = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect();
                lines.push(format!("{} {}", key.join("/"), path.to_string_lossy()));
            }
        }
        lines.sort();
        let mut text = lines.join("\n");
        text.push('\n');
        text
    }

    #[test]
    fn tree_manifest_lists_every_file_under_its_key() {
        let root = tmp_dir().join("tree_manifest");
        let nested = root.join("_main").join("pkg");
        fs::create_dir_all(&nested).expect("tree must be creatable");
        fs::write(nested.join("tool.exe"), "").expect("file must write");
        let text = tree_manifest(&root);
        let expected = format!("_main/pkg/tool.exe {}\n", nested.join("tool.exe").display());
        assert_eq!(text, expected);
    }

    fn tree_rooted_manifest(text: &str, tree: &Path) -> String {
        let rooted = !tree.as_os_str().is_empty() && tree.is_dir();
        let root_text = tree.to_string_lossy();
        let root = root_text.trim_end_matches('/');
        let mut out = String::with_capacity(text.len());
        for line in text.lines() {
            let in_tree = line
                .split_once(' ')
                .filter(|pair| rooted && !pair.0.is_empty() && !line.starts_with(' '))
                .filter(|pair| pair.0.split('/').any(|part| has_extension(part, "venv")))
                .map(|pair| (pair.0, format!("{root}/{}", pair.0)))
                .filter(|entry| Path::new(&entry.1).symlink_metadata().is_ok());
            match in_tree {
                Some(entry) => write!(out, "{} {}", entry.0, entry.1).expect("write to String"),
                None => out.push_str(line),
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn tree_rooted_manifest_maps_entries_into_the_tree() {
        let tmp = tmp_dir();
        let tree = tmp.join("tree_rooted").join("tree");
        let venv = tree.join("_main").join("pkg").join(".hello.venv");
        fs::create_dir_all(&venv).expect("tree must be creatable");
        fs::write(venv.join("pyvenv.cfg"), "").expect("file must write");
        fs::write(tree.join("_main").join("pkg").join("hello.exe"), "").expect("file must write");
        let text = "_main/pkg/.hello.venv/pyvenv.cfg /out/bin/pkg/.hello.venv/pyvenv.cfg\n\
                    _main/pkg/.hello.venv /out/bin/pkg/.hello.venv\n\
                    _main/pkg/hello.exe /out/bin/pkg/hello.exe\n\
                    _main/pkg/absent /out/bin/pkg/absent\n\
                    _main/pkg/empty \n";
        let root = tree.display();
        let expected = format!(
            "_main/pkg/.hello.venv/pyvenv.cfg {root}/_main/pkg/.hello.venv/pyvenv.cfg\n\
             _main/pkg/.hello.venv {root}/_main/pkg/.hello.venv\n\
             _main/pkg/hello.exe /out/bin/pkg/hello.exe\n\
             _main/pkg/absent /out/bin/pkg/absent\n_main/pkg/empty \n",
        );
        assert_eq!(tree_rooted_manifest(text, &tree), expected);
        let missing = tmp.join("tree_rooted").join("missing");
        assert_eq!(tree_rooted_manifest(text, &missing), text);
        assert_eq!(tree_rooted_manifest(text, Path::new("")), text);
    }

    fn var(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        name.into()
    }
}
