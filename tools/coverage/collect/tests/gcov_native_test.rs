//! Native gcov coverage collection tests.

#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    struct Fixture {
        gcov: PathBuf,
        notes: Vec<String>,
        tests: Vec<PathBuf>,
    }

    struct Run {
        coverage_dir: PathBuf,
        gcov: PathBuf,
        manifest: PathBuf,
        root: PathBuf,
    }

    impl Run {
        fn manifest_entries(&self) -> Vec<String> {
            fs::read_to_string(&self.manifest)
                .unwrap()
                .lines()
                .map(str::to_owned)
                .collect()
        }
    }

    fn absolute(path: &str) -> PathBuf {
        env::current_dir().unwrap().join(path)
    }

    fn read_fixture(var: &str) -> Fixture {
        let text = fs::read_to_string(env::var(var).unwrap()).unwrap();
        let mut fixture = Fixture {
            gcov: PathBuf::new(),
            notes: Vec::new(),
            tests: Vec::new(),
        };
        for line in text.lines() {
            match line.split_once('=').unwrap() {
                ("test", path) => fixture.tests.push(absolute(path)),
                ("gcno", pair) => fixture.notes.push(pair.to_owned()),
                ("gcov", path) => fixture.gcov = absolute(path),
                (kind, _) => panic!("unknown fixture line {kind}"),
            }
        }
        fixture
    }

    fn gcda_files(dir: &Path, found: &mut Vec<PathBuf>) {
        for path in fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
        {
            if path.is_dir() {
                gcda_files(&path, found);
                continue;
            }
            if path.extension().is_some_and(|ext| ext == "gcda") {
                found.push(path);
            }
        }
    }

    fn setup(name: &str) -> Run {
        let fixture = read_fixture("GCOV_FIXTURE");
        let base = Path::new(&env::var("TEST_TMPDIR").unwrap()).join(name);
        let root = base.join("root");
        let coverage_dir = base.join("cov");
        fs::create_dir_all(&coverage_dir).unwrap();
        let mut manifest = String::new();
        for pair in &fixture.notes {
            let (path, source) = pair.split_once('=').unwrap();
            let dest = root.join(path);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            let _copied: u64 = fs::copy(absolute(source), dest).unwrap();
            manifest.push_str(path);
            manifest.push('\n');
        }
        let manifest_path = base.join("manifest.txt");
        fs::write(&manifest_path, manifest).unwrap();
        for test in &fixture.tests {
            let status = Command::new(test)
                .env("GCOV_PREFIX", &coverage_dir)
                .status()
                .unwrap();
            assert!(status.success(), "{} failed", test.display());
        }
        Run {
            coverage_dir,
            gcov: fixture.gcov,
            manifest: manifest_path,
            root,
        }
    }

    fn collect(run: &Run) -> Output {
        let execroot = run.root.parent().unwrap().join("execroot");
        fs::create_dir_all(&execroot).expect("create execroot");
        drop(symlink(
            env::var("TEST_SRCDIR").unwrap(),
            execroot.join("external"),
        ));
        Command::new(absolute(&env::var("COLLECT_NATIVE").unwrap()))
            .env("EXECROOT", execroot)
            .env("GCOV", &run.gcov)
            .env("ROOT", &run.root)
            .env("COVERAGE_DIR", &run.coverage_dir)
            .env("COVERAGE_MANIFEST", &run.manifest)
            .output()
            .unwrap()
    }

    #[test]
    fn reports_hit_and_missed_lines() {
        let run = setup("report");
        let out = collect(&run);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let lcov = fs::read_to_string(run.coverage_dir.join("coverage.dat")).unwrap();
        assert!(
            lcov.contains("SF:cc/tests/fixtures/gcc_coverage/lib.c"),
            "{lcov}"
        );
        let counts: Vec<u64> = lcov
            .lines()
            .filter_map(|text| text.strip_prefix("DA:")?.split_once(',')?.1.parse().ok())
            .collect();
        assert!(counts.iter().any(|&count| count > 0), "{lcov}");
        assert!(counts.contains(&0), "{lcov}");
    }

    #[test]
    fn reports_shared_library_lines() {
        let run = setup("shared");
        let out = collect(&run);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let lcov = fs::read_to_string(run.coverage_dir.join("coverage.dat")).unwrap();
        let record = lcov
            .split("end_of_record")
            .find(|record| record.contains("SF:cc/tests/fixtures/shared/greet.cc"))
            .unwrap_or_else(|| panic!("{lcov}"));
        let hit = record
            .lines()
            .filter_map(|text| {
                text.strip_prefix("DA:")?
                    .split_once(',')?
                    .1
                    .parse::<u64>()
                    .ok()
            })
            .any(|count| count > 0);
        assert!(hit, "{record}");
    }

    fn line_counts(lcov: &str, source: &str) -> Vec<(u64, u64)> {
        let record = lcov
            .split("end_of_record")
            .find(|candidate| candidate.contains(&format!("SF:{source}")))
            .unwrap_or_else(|| panic!("{lcov}"));
        record
            .lines()
            .filter_map(|text| {
                let (line, count) = text.strip_prefix("DA:")?.split_once(',')?;
                Some((line.parse().ok()?, count.parse().ok()?))
            })
            .collect()
    }

    #[test]
    fn merged_runs_add_hit_counts() {
        let source = "cc/tests/fixtures/gcc_coverage/lib.c";
        let merge_dir = Path::new(&env::var("TEST_TMPDIR").unwrap()).join("merged");
        fs::create_dir_all(&merge_dir).unwrap();
        let mut single = Vec::new();
        for name in ["first", "second"] {
            let run = setup(name);
            let out = collect(&run);
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let lcov = fs::read_to_string(run.coverage_dir.join("coverage.dat")).unwrap();
            fs::write(merge_dir.join(format!("{name}.dat")), &lcov).unwrap();
            single = line_counts(&lcov, source);
        }
        assert!(single.iter().any(|&(_, count)| count > 0));
        assert!(single.iter().any(|&(_, count)| count == 0));
        let output = merge_dir.join("merged.out");
        let status = Command::new(absolute(&env::var("LCOV_MERGER").unwrap()))
            .arg(format!("--coverage_dir={}", merge_dir.display()))
            .arg(format!("--output_file={}", output.display()))
            .status()
            .unwrap();
        assert!(status.success());
        let merged = line_counts(&fs::read_to_string(&output).unwrap(), source);
        let doubled: Vec<(u64, u64)> = single
            .iter()
            .map(|&(line, count)| (line, count * 2))
            .collect();
        assert_eq!(merged, doubled);
    }

    #[test]
    fn fails_on_stale_gcda() {
        let run = setup("stale");
        let alt = read_fixture("GCOV_FIXTURE_ALT");
        let mut replaced = false;
        for pair in &alt.notes {
            let (alt_path, source) = pair.split_once('=').unwrap();
            let name = Path::new(alt_path).file_name().unwrap();
            if name != "lib.pic.gcno" {
                continue;
            }
            let dest = run
                .manifest_entries()
                .into_iter()
                .find(|candidate| Path::new(candidate).file_name() == Some(name))
                .unwrap();
            let target = run.root.join(dest);
            fs::remove_file(&target).unwrap();
            let _copied: u64 = fs::copy(absolute(source), target).unwrap();
            replaced = true;
        }
        assert!(replaced);
        let out = collect(&run);
        assert!(!out.status.success());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("lib.pic.gcda"), "{stderr}");
    }

    #[test]
    fn fails_on_wrong_gcda_version() {
        let run = setup("corrupt");
        let mut gcdas = Vec::new();
        gcda_files(&run.coverage_dir, &mut gcdas);
        assert_ne!(gcdas, Vec::<PathBuf>::new());
        for gcda in &gcdas {
            let mut bytes = fs::read(gcda).unwrap();
            bytes[4..8].copy_from_slice(b"0000");
            fs::write(gcda, bytes).unwrap();
        }
        let out = collect(&run);
        assert!(!out.status.success());
        let stderr = String::from_utf8_lossy(&out.stderr);
        let name = gcdas
            .iter()
            .map(|gcda| gcda.file_name().unwrap().to_string_lossy())
            .find(|name| stderr.contains(name.as_ref()));
        assert!(name.is_some(), "{stderr}");
    }
}
