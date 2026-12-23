use std::path::{Path, PathBuf};

use dx_atomic_fs::path_io::read_to_string_if_exists;
use dx_path::host::Os;
use dx_plan::args::{Command, Invocation};

const FIRST_RUN_NOTICE: &str = "dx: first run in this workspace; Bazel will fetch toolchains and dependencies and this can take several minutes";

const ROOT_FLAGS: [&str; 2] = ["--output_user_root", "--output_base"];

fn rc_files(workspace: &Path, env_get: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut files = vec![workspace.join(".bazelrc")];
    if let Some(home) = dx_host_env::home_with(env_get) {
        files.push(PathBuf::from(home).join(".bazelrc"));
    }
    files.push(PathBuf::from("/etc/bazel.bazelrc"));
    files
}

fn rc_imports(text: &str, workspace: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in text.lines() {
        let mut tokens = line.split_whitespace();
        if !matches!(tokens.next(), Some("import" | "try-import")) {
            continue;
        }
        let Some(path) = tokens.next() else { continue };
        let path_3 = path.trim_matches('"');
        let path_2 = match path_3.strip_prefix("%workspace%") {
            Some(rest) => workspace.join(rest.trim_start_matches(['/', '\\'])),
            None => PathBuf::from(path_3),
        };
        paths.push(path_2);
    }
    paths
}

fn startup_moves_root(text: &str) -> bool {
    text.lines().any(|line| {
        let line_2 = line.split('#').next().unwrap_or("");
        let mut tokens = line_2.split_whitespace();
        let Some(command) = tokens.next() else {
            return false;
        };
        (command == "startup" || command.starts_with("startup:"))
            && tokens.any(|token| {
                let name = token.split('=').next().unwrap_or(token);
                ROOT_FLAGS.contains(&name)
            })
    })
}

fn rc_moves_output_root(workspace: &Path, env_get: &dyn Fn(&str) -> Option<String>) -> bool {
    let mut pending = rc_files(workspace, env_get);
    let mut seen: Vec<PathBuf> = Vec::new();
    while let Some(file) = pending.pop() {
        if seen.contains(&file) || seen.len() > 64 {
            continue;
        }
        seen.push(file.clone());
        let text = match read_to_string_if_exists(&file) {
            Ok(Some(text)) => text,
            Ok(None) => continue,
            Err(_) => return true,
        };
        if startup_moves_root(&text) {
            return true;
        }
        pending.extend(rc_imports(&text, workspace));
    }
    false
}

fn output_root_detectable(os: Os) -> bool {
    os != Os::Windows
}

fn first_run(
    workspace: &Path,
    startup_options: &[String],
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Option<bool> {
    let set = |name: &str| env_get(name).is_some_and(|value| !value.is_empty());
    if !output_root_detectable(Os::host()) || set("TEST_TMPDIR") || set("BAZEL_TEST") {
        return None;
    }
    let mut roots = None;
    for option in startup_options {
        if let Some(base) = option.strip_prefix("--output_base=") {
            return Some(!Path::new(base).join("DO_NOT_BUILD_HERE").is_file());
        }
        if let Some(root) = option.strip_prefix("--output_user_root=") {
            roots = Some(vec![PathBuf::from(root)]);
        } else if option.starts_with("--bazelrc") || option.starts_with("--output_") {
            return None;
        }
    }
    let roots_2 = match roots {
        Some(roots_inner) => roots_inner,
        None if rc_moves_output_root(workspace, env_get) => return None,
        None => dx_worktree::host::default_output_roots(env_get, Os::host()),
    };
    Some(!dx_worktree::host::has_output_base(&roots_2, workspace))
}

#[inline]
pub fn first_run_notice(
    invocation: &Invocation,
    workspace: &Path,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Option<&'static str> {
    if !invocation.chatty() {
        return None;
    }
    let root = if init_generates(invocation) {
        workspace.join(invocation.targets.first().map_or("", String::as_str))
    } else if bazel_backed(invocation.command) && workspace.join("MODULE.bazel").is_file() {
        workspace.to_path_buf()
    } else {
        return None;
    };
    let first = first_run(&root, &invocation.bazel_startup_options, env_get);
    (first == Some(true)).then_some(FIRST_RUN_NOTICE)
}

fn init_generates(invocation: &Invocation) -> bool {
    invocation.command == Command::Init && invocation.applies() && !invocation.no_generate
}

#[must_use]
#[inline]
pub const fn bazel_backed(command: Command) -> bool {
    matches!(
        command,
        Command::Build
            | Command::Test
            | Command::Coverage
            | Command::Bench
            | Command::Run
            | Command::Deploy
            | Command::Fuzz
            | Command::Check
            | Command::Lint
            | Command::Format
            | Command::Typecheck
            | Command::Generate
            | Command::Fetch
    )
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use dx_output::OutputMode;
    use std::collections::BTreeMap;
    use std::fs;

    #[test]
    fn output_root_detection_is_skipped_only_on_windows() {
        assert!(output_root_detectable(Os::Linux));
        assert!(output_root_detectable(Os::Macos));
        assert!(!output_root_detectable(Os::Windows));
    }

    struct Host {
        _scratch: dx_test_scratch::TempDir,
        env: BTreeMap<String, String>,
        home: PathBuf,
        workspace: PathBuf,
    }

    impl Host {
        fn base(root: &Path, name: &str, workspace: &Path) -> PathBuf {
            let base = root.join(name);
            fs::create_dir_all(&base).expect("base");
            fs::write(
                base.join("DO_NOT_BUILD_HERE"),
                format!("{}\n", workspace.display()),
            )
            .expect("marker");
            fs::write(base.join("lock"), "").expect("lock");
            base
        }

        fn default_root(&self) -> PathBuf {
            self.home.join(".cache/bazel/_bazel_me")
        }

        fn first_run(&self, startup: &[&str]) -> Option<bool> {
            let startup_2: Vec<String> = startup.iter().map(|item| (*item).to_owned()).collect();
            first_run(&self.workspace, &startup_2, &self.get())
        }

        fn get(&self) -> impl Fn(&str) -> Option<String> + '_ {
            |name| self.env.get(name).cloned()
        }

        fn new() -> Self {
            let scratch = dx_test_scratch::tempdir("dx-first-run-");
            let home = scratch.path().join("home");
            let workspace = scratch.path().join("ws");
            fs::create_dir_all(&home).expect("home");
            fs::create_dir_all(&workspace).expect("ws");
            fs::write(workspace.join("MODULE.bazel"), "").expect("module");
            let env = BTreeMap::from([
                ("HOME".to_owned(), home.display().to_string()),
                ("USER".to_owned(), "me".to_owned()),
                (
                    "XDG_CACHE_HOME".to_owned(),
                    home.join(".cache").display().to_string(),
                ),
            ]);
            Self {
                _scratch: scratch,
                env,
                home,
                workspace,
            }
        }
    }

    #[test]
    fn no_output_root_is_a_first_run() {
        assert_eq!(Host::new().first_run(&[]), Some(true));
    }

    #[test]
    fn an_output_base_for_this_workspace_is_not_a_first_run() {
        let host = Host::new();
        drop(Host::base(&host.default_root(), "abc", &host.workspace));
        assert_eq!(host.first_run(&[]), Some(false));
    }

    #[test]
    fn another_workspace_base_is_still_a_first_run() {
        let host = Host::new();
        drop(Host::base(
            &host.default_root(),
            "abc",
            Path::new("/elsewhere/ws"),
        ));
        assert_eq!(host.first_run(&[]), Some(true));
    }

    #[test]
    fn explicit_output_base_is_checked_directly() {
        let host = Host::new();
        let base = host.home.join("ob");
        let flag = format!("--output_base={}", base.display());
        assert_eq!(host.first_run(&[&flag]), Some(true));
        drop(Host::base(&host.home, "ob", &host.workspace));
        assert_eq!(host.first_run(&[&flag]), Some(false));
    }

    #[test]
    fn explicit_output_user_root_replaces_the_default_roots() {
        let host = Host::new();
        drop(Host::base(&host.default_root(), "abc", &host.workspace));
        let root = host.home.join("our");
        let flag = format!("--output_user_root={}", root.display());
        assert_eq!(host.first_run(&[&flag]), Some(true));
        drop(Host::base(&root, "abc", &host.workspace));
        assert_eq!(host.first_run(&[&flag]), Some(false));
    }

    #[test]
    fn an_rc_that_moves_the_output_root_makes_it_unknown() {
        let host = Host::new();
        fs::write(
            host.home.join(".bazelrc"),
            "startup --output_user_root=/big/disk\n",
        )
        .expect("home rc");
        assert_eq!(host.first_run(&[]), None);
    }

    #[test]
    fn an_rc_that_cannot_be_read_makes_the_output_root_unknown() {
        let host = Host::new();
        fs::create_dir_all(host.home.join(".bazelrc")).expect("a directory as the rc");
        assert_eq!(host.first_run(&[]), None);
    }

    #[test]
    fn rc_mentions_that_do_not_set_the_flag_are_ignored() {
        let host = Host::new();
        let rc = host.workspace.join(".bazelrc");
        for text in [
            "# do not pass --output_base here\n",
            "startup --foo # --output_base=x\n",
            "build --output_base=/x\n",
            "build --action_env=output_base_x\n",
        ] {
            fs::write(&rc, text).expect("rc");
            assert_eq!(host.first_run(&[]), Some(true), "{text}");
        }
        for text in [
            "startup --output_user_root=/x\n",
            "startup:ci --output_base /x\n",
            "startup --output_base=/x # big disk\n",
        ] {
            fs::write(&rc, text).expect("rc");
            assert_eq!(host.first_run(&[]), None, "{text}");
        }
    }

    #[test]
    fn a_workspace_rc_import_that_moves_the_output_root_makes_it_unknown() {
        let host = Host::new();
        fs::write(
            host.workspace.join(".bazelrc"),
            "try-import %workspace%/user.bazelrc\n",
        )
        .expect("rc");
        assert_eq!(host.first_run(&[]), Some(true));
        fs::write(
            host.workspace.join("user.bazelrc"),
            "startup --output_base=/x\n",
        )
        .expect("user rc");
        assert_eq!(host.first_run(&[]), None);
    }

    #[test]
    fn under_bazel_test_the_output_root_is_unknown() {
        let mut host = Host::new();
        drop(
            host.env
                .insert("TEST_TMPDIR".to_owned(), "/tmp/t".to_owned()),
        );
        assert_eq!(host.first_run(&[]), None);
        drop(host.env.remove("TEST_TMPDIR"));
        drop(host.env.insert("BAZEL_TEST".to_owned(), "1".to_owned()));
        assert_eq!(host.first_run(&[]), None);
    }

    fn invocation(args: &[&str]) -> Invocation {
        let args_2: Vec<String> = args.iter().map(|text| (*text).to_owned()).collect();
        dx_plan::args::parse(&args_2).expect("parse")
    }

    #[test]
    fn notice_prints_only_for_chatty_bazel_commands() {
        let host = Host::new();
        let get = host.get();
        for args in [
            &["test"][..],
            &["build", "//..."],
            &["run", "//app:bin"],
            &["lint"],
            &["check"],
            &["format"],
            &["typecheck"],
            &["generate"],
        ] {
            assert_eq!(
                first_run_notice(&invocation(args), &host.workspace, &get),
                Some(FIRST_RUN_NOTICE),
                "{args:?}"
            );
        }
        for args in [&["test", "--quiet"][..], &["test", "--output=json"]] {
            assert_eq!(
                first_run_notice(&invocation(args), &host.workspace, &get),
                None,
                "{args:?}"
            );
        }
        let json = invocation(&["test", "--output=json"]);
        assert_eq!(json.output, OutputMode::Json);
    }

    #[test]
    fn init_that_generates_prints_the_notice_before_the_module_exists() {
        let host = Host::new();
        fs::remove_file(host.workspace.join("MODULE.bazel")).expect("rm");
        let get = host.get();
        let notice = |args: &[&str]| first_run_notice(&invocation(args), &host.workspace, &get);
        assert_eq!(notice(&["init", "--apply"]), Some(FIRST_RUN_NOTICE));
        assert_eq!(notice(&["init", "--apply", "app"]), Some(FIRST_RUN_NOTICE));
        for args in [
            &["init"][..],
            &["init", "--apply", "--no-generate"],
            &["init", "--apply", "--quiet"],
        ] {
            assert_eq!(notice(args), None, "{args:?}");
        }
    }

    #[test]
    fn init_checks_the_directory_it_sets_up_for_an_earlier_run() {
        let host = Host::new();
        let get = host.get();
        let notice = |args: &[&str]| first_run_notice(&invocation(args), &host.workspace, &get);
        drop(Host::base(
            &host.default_root(),
            "abc",
            &host.workspace.join("app"),
        ));
        assert_eq!(notice(&["init", "--apply", "app"]), None);
        assert_eq!(notice(&["init", "--apply"]), Some(FIRST_RUN_NOTICE));
    }

    #[test]
    fn notice_needs_a_bazel_module() {
        let host = Host::new();
        fs::remove_file(host.workspace.join("MODULE.bazel")).expect("rm");
        let get = host.get();
        assert_eq!(
            first_run_notice(&invocation(&["test"]), &host.workspace, &get),
            None
        );
    }
}
