use dx_testing::{CommandExt as _, env_file, path_text, read};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Newcomer {
    base: PathBuf,
    bin: String,
    home: PathBuf,
    cwd: PathBuf,
    created: Vec<PathBuf>,
}

fn run(command: &mut Command) {
    let output = command
        .run_output()
        .unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert!(
        output.status.success(),
        "{command:?}: {}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn created_file(line: &str) -> Option<&str> {
    line.strip_prefix("Create `")?.strip_suffix("`.")
}

fn labels(page: &str) -> Vec<(&str, &str)> {
    page.split('`')
        .filter_map(|span| span.strip_prefix("//")?.split_once(':'))
        .collect()
}

impl Newcomer {
    fn new(base: &Path) -> Self {
        let home = base.join("home");
        let cwd = base.join("projects");
        for dir in [&home, &cwd] {
            fs::create_dir_all(dir).expect("directory");
        }
        let fakes =
            dx_testing::fake_generate_bazel_path(&base.join("bin"), &env_file("DX_FAKE_GENERATE"));
        Self {
            base: base.to_path_buf(),
            bin: dx_test_git::path_with_git([PathBuf::from(fakes)])
                .into_string()
                .expect("UTF-8 PATH"),
            home,
            cwd,
            created: Vec::new(),
        }
    }

    fn follow(&mut self, page: &str) {
        let mut lines = page.lines();
        let mut file = None;
        while let Some(line) = lines.next() {
            let Some(language) = line.strip_prefix("```") else {
                file = created_file(line).or(file);
                continue;
            };
            let block: Vec<&str> = lines.by_ref().take_while(|text| *text != "```").collect();
            match (file.take(), language) {
                (Some(path), _) => self.create(path, &block),
                (None, "sh") => {
                    for command in block {
                        self.enter(command);
                    }
                }
                (None, _) => {}
            }
        }
    }

    fn create(&mut self, name: &str, block: &[&str]) {
        let path = self.cwd.join(name);
        fs::write(&path, format!("{}\n", block.join("\n")))
            .unwrap_or_else(|error| panic!("create {name}: {error}"));
        self.created.push(path);
    }

    fn at(&self, path: &str) -> PathBuf {
        path.strip_prefix("~/")
            .map_or_else(|| self.cwd.join(path), |rest| self.home.join(rest))
    }

    fn enter(&mut self, line: &str) {
        let tokens = dx_rc::tokenize(line);
        let words: Vec<&str> = tokens.iter().map(String::as_str).collect();
        match words.as_slice() {
            [] | ["curl" | "chmod", ..] | ["git", "push", ..] => {}
            ["mkdir", paths @ ..] => {
                for path in paths.iter().filter(|path| !path.starts_with('-')) {
                    fs::create_dir_all(self.at(path))
                        .unwrap_or_else(|error| panic!("{line}: {error}"));
                }
            }
            ["cd", dir] => {
                self.cwd = self.at(dir);
                assert!(self.cwd.is_dir(), "{line}: no such directory");
            }
            ["git", args @ ..] => drop(dx_test_git::git_ok(&self.cwd, &self.base, args)),
            ["dx", args @ ..] if matches!(args, ["init" | "generate", ..]) => self.dx(args),
            ["dx", args @ ..] => {
                if let Err(error) = dx_plan::args::parse(args) {
                    panic!("{line}: {error}");
                }
            }
            _ => panic!("{line}: this test cannot run that program"),
        }
    }

    fn dx(&self, args: &[&str]) {
        let gazelle = path_text(&env_file("DX_GAZELLE_BIN"));
        let releases = dx_testing::http::unpublished_release_base();
        let envs = [
            ("DX_RELEASE_BASE_URL", releases.as_str()),
            ("DX_FAKE_GAZELLE", gazelle.as_str()),
            ("PATH", self.bin.as_str()),
        ];
        let mut command =
            dx_testing::command_for(&dx_testing::dx_binary(), &envs).expect("dx command");
        let accepts = if matches!(args, ["init", ..]) && args.contains(&"--apply") {
            dx_testing::cli::host_license_args()
        } else {
            Vec::new()
        };
        run(dx_testing::hermetic_env(&mut command, &self.home)
            .current_dir(&self.cwd)
            .args(args)
            .args(accepts)
            .arg("--workspace")
            .arg(&self.cwd));
    }

    fn lint(&self, args: &[&str]) {
        run(Command::new(env_file("DX_RUFF"))
            .current_dir(&self.cwd)
            .args(args)
            .arg("--no-cache")
            .arg("--config")
            .arg(env_file("DX_RUFF_CONFIG")));
    }
}

#[test]
fn a_newcomer_can_follow_the_tutorial() {
    let scratch = dx_test_scratch::tempdir("tutorial");
    let page = read(&env_file("DX_TUTORIAL"));
    let mut newcomer = Newcomer::new(scratch.path());
    newcomer.follow(&page);

    assert!(!newcomer.created.is_empty(), "the tutorial creates no file");
    for path in &newcomer.created {
        let source = path.file_name().expect("file name").to_string_lossy();
        let build = read(&path.with_file_name("BUILD.bazel"));
        assert!(
            build.contains(&format!("\"{source}\"")),
            "no target has {}\n{build}",
            path.display()
        );
    }
    for (package, name) in labels(&page) {
        let build = read(&newcomer.cwd.join(package).join("BUILD.bazel"));
        assert!(
            build.contains(&format!("name = \"{name}\"")),
            "//{package}:{name} does not exist\n{build}"
        );
    }
    newcomer.lint(&["check"]);
    newcomer.lint(&["format", "--check"]);
    let committed = [
        "ls-files",
        "--error-unmatch",
        ".dx/bazelrc",
        ".github/workflows/ci.yml",
    ];
    drop(dx_test_git::git_ok(
        &newcomer.cwd,
        &newcomer.base,
        &committed,
    ));
}
