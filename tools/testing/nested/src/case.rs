use crate::capture::{capture, watched};
use crate::command::bazel_command_at;
use crate::compose;
use crate::config::{Config, names_uploads};
use crate::consumer::{consumer_module, seed_rules_dx_lock};
use crate::heap::HeapWatch;
use crate::record;
use crate::server::Server;
use crate::session::{CONFIG, HOME, RELEASE, SERVER, release_at_exit};
use alloc::rc::Rc;
use alloc::rc::Weak;
use core::cell::Ref;
use core::cell::RefCell;
use core::ops::Deref;
use dx_testing::Run;
use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::sync::MutexGuard;
use std::sync::PoisonError;

type Lease = RefCell<MutexGuard<'static, Option<Server>>>;

#[derive(Debug)]
pub struct Case {
    pub(crate) lease: Rc<Lease>,
    pub(crate) root: PathBuf,
}

impl Case {
    #[must_use]
    #[inline]
    pub fn bazel(&self, args: &[&str]) -> Run {
        bazel_in(&self.root, args)
    }

    #[must_use]
    #[inline]
    pub fn bazel_command(&self, args: &[&str]) -> Command {
        bazel_command_at(self.server().home(), &self.root, args, &[])
    }

    #[must_use]
    #[track_caller]
    #[inline]
    pub fn command(&self, bin: &Path, envs: &[(&str, &str)]) -> Command {
        self.server()
            .command(bin, envs)
            .unwrap_or_else(|error| panic!("nested bazel: {error}"))
    }

    #[must_use]
    #[track_caller]
    #[inline]
    pub fn capture(&self, command: Command, what: &str) -> Run {
        let watch = {
            let server = self.server();
            HeapWatch::new(server.user_root.clone(), &server.config.heap)
        };
        watched(command, what, watch.as_ref())
    }

    #[inline]
    pub fn consumer(name: &str, extra_module: &str) -> Result<Self, String> {
        Ok(Self::consumer_at(
            name,
            &dx_testing::rules_dx_source()?,
            extra_module,
        ))
    }

    #[must_use]
    #[inline]
    pub fn consumer_at(name: &str, rules: &Path, extra_module: &str) -> Self {
        let case = case(name);
        case.write(
            ".bazelversion",
            &dx_testing::read(&rules.join(".bazelversion")),
        );
        let version = dx_testing::rules_dx_version(rules).unwrap_or_else(|error| panic!("{error}"));
        case.write(
            "MODULE.bazel",
            &consumer_module(rules, &version, extra_module),
        );
        seed_rules_dx_lock(case.root(), rules);
        case.write(
            dx_preset::PRESET_FILE,
            &dx_preset::render(dx_preset::DEFAULT_REPO),
        );
        case.write(".bazelrc", &format!("{}\n", dx_preset::import_line()));
        case.write("REPO.bazel", "ignore_directories([\".dx\"])\n");
        case
    }

    #[must_use]
    #[inline]
    pub fn files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        files_under(&self.root)
    }

    #[must_use]
    #[inline]
    pub fn composed_consumer_at(
        name: &str,
        rules: &Path,
        composed: &compose::Composed,
        extra_module: &str,
    ) -> Self {
        let case = Self::consumer_at(
            name,
            rules,
            &format!("{}{extra_module}", composed.module_body),
        );
        for (rel, text) in &composed.files {
            case.write(rel, text);
        }
        if !composed.preset.is_empty() {
            let preset = dx_preset::PRESET_FILE;
            let text = dx_testing::read(&case.root().join(preset));
            case.write(preset, &format!("{text}{}", composed.preset));
        }
        case
    }

    #[must_use]
    #[track_caller]
    #[inline]
    pub fn refetched(&self, args: &[&str], log: &str) -> Vec<String> {
        let tmpdir = PathBuf::from(env::var_os("TEST_TMPDIR").expect("TEST_TMPDIR"));
        let log_path = tmpdir.join(log);
        dx_atomic_fs::discard_file(&log_path);
        let flag = format!(
            "--experimental_workspace_rules_log_file={}",
            log_path.display()
        );
        let mut full = args.to_vec();
        full.push(&flag);
        let run = self.bazel(&full);
        assert!(run.status.success(), "{}", run.combined());
        let local =
            compose::local_override_repos(&dx_testing::read(&self.root().join("MODULE.bazel")));
        record::contexts(&log_path)
            .unwrap_or_else(|error| panic!("{error}"))
            .into_iter()
            .filter(|context| !local.contains(context))
            .collect()
    }

    #[track_caller]
    #[inline]
    pub fn keep(&self, name: &str) {
        let mut guard = self.lease.borrow_mut();
        guard
            .as_mut()
            .unwrap_or_else(|| panic!("nested bazel: the server was released"))
            .keep(name);
    }

    #[must_use]
    #[inline]
    pub fn reads_remote_cache(&self) -> bool {
        self.server().config.remote.is_some()
    }

    #[must_use]
    #[inline]
    pub fn seeds_remote_cache(&self) -> bool {
        self.server()
            .config
            .remote
            .as_deref()
            .is_some_and(names_uploads)
    }

    #[must_use]
    #[inline]
    pub fn repository_cache(&self) -> PathBuf {
        self.server().repository_cache()
    }

    #[must_use]
    #[inline]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    #[inline]
    pub fn run(&self, bin: &Path, args: &[&str], envs: &[(&str, &str)]) -> Run {
        let mut command = self.command(bin, envs);
        let _args = command.args(args);
        capture(command, &bin.display().to_string())
    }

    #[inline]
    pub fn seed_rules_dx_lock(&self) -> Result<(), String> {
        seed_rules_dx_lock(&self.root, &dx_testing::rules_dx_source()?);
        Ok(())
    }

    #[track_caller]
    fn server(&self) -> Ref<'_, Server> {
        Ref::map(self.lease.borrow(), |guard| {
            guard
                .as_ref()
                .unwrap_or_else(|| panic!("nested bazel: the server was released"))
        })
    }

    #[must_use]
    #[inline]
    pub fn servers(&self) -> Vec<u32> {
        self.server().servers()
    }

    #[track_caller]
    #[inline]
    pub fn shutdown_server(&self) {
        let mut guard = self.lease.borrow_mut();
        let server = guard
            .as_mut()
            .unwrap_or_else(|| panic!("nested bazel: the server was released"));
        let left = server.shutdown();
        assert!(left.is_empty(), "nested bazel: servers survived: {left:?}");
        assert!(
            server.servers().is_empty(),
            "nested bazel: servers survived the shutdown"
        );
        drop(guard);
    }

    #[must_use]
    #[inline]
    pub fn user_root(&self) -> PathBuf {
        self.server().user_root()
    }

    #[must_use]
    #[inline]
    pub fn wrapper(&self) -> PathBuf {
        self.server().wrapper()
    }

    #[inline]
    pub fn write<R>(&self, rel: R, text: &str)
    where
        R: AsRef<Path>,
    {
        dx_testing::write(&self.root.join(rel), text);
    }

    #[inline]
    pub fn write_sources(&self, manifest_env: &str) {
        let key = dx_testing::must(env::var(manifest_env), manifest_env);
        for line in dx_testing::read_runfiles(&key).lines() {
            let (package, path) = line
                .split_once('\t')
                .unwrap_or_else(|| panic!("{key}: no package in `{line}`"));
            let text = dx_testing::read_runfiles(&dx_testing::rlocation_key(path));
            self.write(path, &text);
            self.write(format!("{package}/BUILD.bazel"), "");
        }
    }
}

impl Deref for Case {
    type Target = Path;

    #[inline]
    fn deref(&self) -> &Path {
        &self.root
    }
}

#[must_use]
#[track_caller]
#[inline]
pub fn case(name: &str) -> Case {
    enter_case(name, false).0
}

#[track_caller]
#[inline]
pub fn empty_output_base(rules: &Path) {
    let bare = case("empty output base");
    bare.write("MODULE.bazel", "");
    let preset = dx_preset::render(dx_preset::DEFAULT_REPO);
    // Why: Bazel restarts its server when the startup options differ from those of the consumers.
    let startup: Vec<&str> = preset
        .lines()
        .filter(|line| line.starts_with("startup"))
        .collect();
    bare.write(".bazelrc", &startup.join("\n"));
    seed_rules_dx_lock(bare.root(), rules);
    // Why: the output base keeps extension results, and only a command whose modules do not use an extension drops its result.
    let _mapping = succeeded(&bare, &["mod", "dump_repo_mapping", ""]);
    let output_base = succeeded(&bare, &["info", "output_base"]);
    let _cleaned = succeeded(&bare, &["clean"]);
    dx_tool_sys::fs::remove_tree(&Path::new(output_base.stdout.trim()).join("external"))
        .unwrap_or_else(|error| panic!("{error}"));
}

#[track_caller]
fn succeeded(case: &Case, args: &[&str]) -> Run {
    let run = case.bazel(args);
    assert!(
        run.status.success(),
        "bazel {}: {}",
        args.join(" "),
        run.combined()
    );
    run
}

#[must_use]
#[track_caller]
#[inline]
pub fn shared_case(name: &str) -> (Case, bool) {
    enter_case(name, true)
}

#[track_caller]
fn enter_case(name: &str, shared: bool) -> (Case, bool) {
    let held = HELD.with(|held| held.borrow().upgrade());
    let lease = held.unwrap_or_else(|| {
        let mut guard = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.is_none() {
            let configured = CONFIG.lock().unwrap_or_else(PoisonError::into_inner).take();
            let config = configured.unwrap_or_else(|| {
                Config::from_env().unwrap_or_else(|error| panic!("nested bazel: {error}"))
            });
            let server =
                Server::acquire(config).unwrap_or_else(|error| panic!("nested bazel: {error}"));
            *HOME.lock().unwrap_or_else(PoisonError::into_inner) = Some(server.home().to_owned());
            *guard = Some(server);
            RELEASE.call_once(release_at_exit);
        }
        let lease = Rc::new(RefCell::new(guard));
        HELD.with(|cell| *cell.borrow_mut() = Rc::downgrade(&lease));
        lease
    });
    let (root, fresh) = lease.borrow_mut().as_mut().map_or_else(
        || panic!("nested bazel: case {name}: no server"),
        |server| {
            if shared {
                server.enter_shared(name)
            } else {
                server.enter().map(|root| (root, true))
            }
            .unwrap_or_else(|error| panic!("nested bazel: case {name}: {error}"))
        },
    );
    (Case { lease, root }, fresh)
}

#[track_caller]
#[inline]
pub fn bazel_in(root: &Path, args: &[&str]) -> Run {
    let home = HOME
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_else(|| panic!("nested bazel: no case has started"));
    let run = capture(bazel_command_at(&home, root, args, &[]), "nested bazel");
    proof(root, args);
    run
}

fn proof(root: &Path, args: &[&str]) {
    let wanted = fs::canonicalize(root).unwrap_or_default();
    let mut seen = Vec::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let raw = fs::read(entry.path().join("cmdline")).unwrap_or_default();
        let line = String::from_utf8_lossy(&raw).into_owned();
        let words: Vec<&str> = line.split('\0').collect();
        let Some(workspace) = words
            .iter()
            .find_map(|word| word.strip_prefix("--workspace_directory="))
        else {
            continue;
        };
        if fs::canonicalize(workspace).ok().as_ref() != Some(&wanted) {
            seen.push(workspace.to_owned());
            continue;
        }
        let stat = fs::read_to_string(entry.path().join("stat")).unwrap_or_default();
        let ticks: u64 = stat
            .rsplit(')')
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .skip(11)
            .take(4)
            .filter_map(|field| field.parse::<u64>().ok())
            .sum();
        let external = words
            .iter()
            .find_map(|word| word.strip_prefix("--output_base="))
            .map(|base| Path::new(base).join("external"))
            .unwrap_or_default();
        let repos: Vec<String> = fs::read_dir(external)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|repo| repo.path().is_dir())
            .map(|repo| repo.file_name().to_string_lossy().into_owned())
            .collect();
        let headers = repos
            .iter()
            .filter(|repo| {
                ["llvm++glibc+", "llvm++kernel_headers+", "llvm++gcc+"]
                    .iter()
                    .any(|prefix| repo.starts_with(prefix))
            })
            .count();
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!(
            "proof: pid={} cpu_ticks={ticks} repos={} headers={headers} command={}\n",
            entry.file_name().to_string_lossy(),
            repos.len(),
            args.first().copied().unwrap_or_default()
        ));
        return;
    }
    let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("proof: no server of {}, but {seen:?}\n", wanted.display()));
}

pub(crate) fn files_under(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    collect_files(root, root, &mut files);
    files
}

#[track_caller]
fn collect_files(dir: &Path, root: &Path, files: &mut Vec<(PathBuf, Vec<u8>)>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("list {}: {error}", dir.display()))
        .map(|entry| {
            entry
                .unwrap_or_else(|error| panic!("entry: {error}"))
                .path()
        })
        .collect();
    entries.sort();
    for path in entries {
        let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
        let name = relative.to_string_lossy();
        if name.starts_with("bazel-") || name == "MODULE.bazel.lock" {
            continue;
        }
        if path.is_dir() {
            collect_files(&path, root, files);
        } else {
            let bytes = match fs::read(&path) {
                Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
                read => read.unwrap_or_else(|error| panic!("read {}: {error}", path.display())),
            };
            files.push((relative, bytes));
        }
    }
}

thread_local! {
    static HELD: RefCell<Weak<Lease>> = const { RefCell::new(Weak::new()) };
}
