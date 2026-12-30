#[cfg(target_os = "macos")]
use dx_apple_ops::xcode::{APPLICATIONS, XCODE_SELECT, XCRUN, developer_dir};
use dx_os_sys_core::fs::{identity_at, is_link, link_dir, link_file, remove_entry};
use dx_path_core::without_verbatim;
use dx_process_core::capture::run_checked;
#[cfg(windows)]
use dx_tool_sys::fs::create_unique_dir;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

#[cfg(test)]
mod tests;

pub type Outputs = BTreeMap<String, Vec<u8>>;

#[derive(Debug, Clone, Copy)]
pub enum Surroundings<'dir> {
    AsBuilt,
    MovedRepositories(&'dir Path),
    OtherHost,
}

#[must_use]
#[inline]
pub fn text(value: &Value) -> String {
    value
        .as_str()
        .unwrap_or_else(|| panic!("the manifest holds {value} in the place of a string"))
        .to_owned()
}

#[must_use]
#[inline]
pub fn flag(value: &Value) -> bool {
    value
        .as_bool()
        .unwrap_or_else(|| panic!("the manifest holds {value} in the place of a boolean"))
}

#[must_use]
#[inline]
pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn link(source: &Path, dest: &Path) -> io::Result<()> {
    if source.is_dir() {
        let is_new = !dest.exists();
        fs::create_dir_all(dest)?;
        for entry in fs::read_dir(fs::canonicalize(source)?)? {
            let entry = entry?;
            let staged = dest.join(entry.file_name());
            if is_new && entry.file_type()?.is_file() {
                link_file(&entry.path(), &staged)?;
            } else {
                link(&entry.path(), &staged)?;
            }
        }
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    if dest.exists() {
        return Ok(());
    }
    link_file(&fs::canonicalize(source)?, dest)
}

// Why: Bazel stages a source directory as one link, and the macOS SDK that every C++ and Rust action reads holds thousands of files.
fn link_input(source: &Path, dest: &Path) -> io::Result<()> {
    if !source.is_dir() {
        return link(source, dest);
    }
    let real = fs::canonicalize(source)?;
    if fs::canonicalize(dest).is_ok_and(|staged| staged == real) {
        return Ok(());
    }
    if dest.exists() {
        for entry in fs::read_dir(&real)? {
            let entry = entry?;
            link_input(&entry.path(), &dest.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    link_dir(&real, dest)
}

// Why: a tool that resolves links sees the same source path in every sandbox of one checkout, so only a copy shows an output that depends on where the checkout is.
fn stage_input(exec_path: &str, source: &Path, dest: &Path) -> io::Result<()> {
    if exec_path.starts_with("bazel-out/") {
        return link(source, dest);
    }
    if exec_path.starts_with("external/") || source.is_dir() {
        return link_input(source, dest);
    }
    if dest.exists() {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, dest).map(drop)
}

fn stage_link(runfile: &str, dest: &Path) -> io::Result<()> {
    if is_link(dest) {
        return Ok(());
    }
    let target = dx_testing_base::runfile_link_target(runfile)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    link_dir(&target, dest)
}

fn copy_input(source: &Path, dest: &Path) -> io::Result<()> {
    if source.is_dir() {
        dx_testing_base::copy_tree(source, dest);
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, dest).map(drop)
}

fn read_output(path: &Path, name: String, outputs: &mut Outputs) -> io::Result<()> {
    if !path.is_dir() {
        let _new = outputs.insert(name, fs::read(path)?);
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let child = format!("{name}/{}", entry.file_name().to_string_lossy());
        read_output(&entry.path(), child, outputs)?;
    }
    Ok(())
}

fn mapped(path: &str, strip: bool) -> String {
    match path
        .strip_prefix("bazel-out/")
        .and_then(|rest| rest.split_once('/'))
    {
        Some((_, tail)) if strip => format!("bazel-out/cfg/{tail}"),
        _ => path.to_owned(),
    }
}

// Why: a command that is not mapped can name bazel-out/cfg too, as the new prefix of -fdebug-prefix-map.
fn is_path_mapped(argv: &[String], outputs: &Value) -> bool {
    let names = |root: &str| argv.iter().any(|arg| arg.contains(root));
    names("bazel-out/cfg/")
        && !list(outputs).iter().any(|out| {
            let path = text(&out[0]);
            let configuration = path
                .strip_prefix("bazel-out/")
                .and_then(|tail| tail.split_once('/'));
            configuration.is_some_and(|(name, _)| names(&format!("bazel-out/{name}/")))
        })
}

fn argv_of(action: &Value) -> Vec<String> {
    list(&action["argv"]).iter().map(text).collect()
}

// Why: Bazel maps an action whose inputs share a mapped path only after it has compared their digests, so its arguments still name the configurations during analysis.
fn is_mapped_at_execution(
    action: &Value,
    staged: impl Fn(&str) -> Result<PathBuf, String>,
) -> Result<bool, String> {
    if !flag(&action["maps_paths"]) {
        return Ok(false);
    }
    let contents = |path: &str| {
        let mut files = Outputs::new();
        read_output(&staged(path)?, String::new(), &mut files)
            .map_err(|err| format!("{path}: {err}"))?;
        Ok::<Outputs, String>(files)
    };
    let mut firsts: BTreeMap<String, (String, bool)> = BTreeMap::new();
    let mut shares_a_path = false;
    let files = list(&action["inputs"])
        .iter()
        .map(|input| (text(&input[0]), !flag(&input[3])))
        .chain(
            list(&action["outputs"])
                .iter()
                .map(|out| (text(&out[0]), false)),
        );
    for (path, has_digest) in files.filter(|(path, _)| path.starts_with("bazel-out/")) {
        let Some((first, first_has_digest)) = firsts.get(&mapped(&path, true)) else {
            let _new = firsts.insert(mapped(&path, true), (path, has_digest));
            continue;
        };
        if *first == path {
            continue;
        }
        if !has_digest || !first_has_digest || contents(first)? != contents(&path)? {
            return Ok(false);
        }
        shares_a_path = true;
    }
    Ok(shares_a_path)
}

// Why: Bazel lists the files of a directory in these commands only when it runs them, so the arguments known during analysis name the directory.
fn with_files_of_trees(root: &Path, mnemonic: &str, argv: Vec<String>) -> io::Result<Vec<String>> {
    let zips = Path::new(argv.first().map_or("", String::as_str))
        .file_stem()
        .is_some_and(|name| name == "zipper");
    if !zips && mnemonic != "CppArchive" {
        return Ok(argv);
    }
    let mut expanded = Vec::with_capacity(argv.len());
    for arg in argv {
        let tree = root.join(&arg);
        if !tree.is_dir() {
            expanded.push(arg);
            continue;
        }
        let mut files = Outputs::new();
        read_output(&tree, String::new(), &mut files)?;
        expanded.extend(files.keys().map(|file| {
            if zips {
                format!("{}={arg}{file}", file.trim_start_matches('/'))
            } else {
                format!("{arg}{file}")
            }
        }));
    }
    Ok(expanded)
}

fn stage_trees(action: &Value, tools: &Value, root: &Path, strip: bool) -> Result<(), String> {
    for tree in list(&action["runfiles_trees"]) {
        let tool = text(tree);
        let executable = list(&action["inputs"])
            .iter()
            .find(|input| text(&input[1]) == tool)
            .map(|input| mapped(&text(&input[0]), strip))
            .ok_or_else(|| format!("{tool} is not an input"))?;
        let base = root.join(format!("{executable}.runfiles"));
        for entry in list(&tools[&tool]) {
            let path = text(&entry[0]);
            if flag(&entry[1]) {
                stage_link(&path, &base.join(&path))
                    .map_err(|err| format!("stage {path}: {err}"))?;
                continue;
            }
            let source = dx_testing_base::rlocation(&path).map_err(|err| err.to_string())?;
            link(&source, &base.join(&path)).map_err(|err| format!("stage {path}: {err}"))?;
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn xcode_query(developer_dir: Option<&str>, args: &[&str]) -> Result<String, String> {
    static ANSWERS: Mutex<BTreeMap<Vec<String>, String>> = Mutex::new(BTreeMap::new());
    let key: Vec<String> = developer_dir
        .iter()
        .chain(args)
        .map(|&part| part.to_owned())
        .collect();
    let mut answers = ANSWERS.lock().map_err(|err| err.to_string())?;
    if let Some(answer) = answers.get(&key) {
        return Ok(answer.clone());
    }
    let (program, rest) = args.split_first().ok_or("empty Xcode query")?;
    let variable = developer_dir.map(|dir| ("DEVELOPER_DIR", dir));
    let mut command = Command::new(program);
    let _command = command.args(rest).envs(variable);
    let output =
        run_checked(&mut command, dx_test_wait::time_left()).map_err(|err| err.to_string())?;
    let answer = output.stdout_text().trim().to_owned();
    let _previous = answers.insert(key, answer.clone());
    Ok(answer)
}

#[cfg(target_os = "macos")]
fn developer_dir_of(version: &str) -> Result<String, String> {
    let selected = xcode_query(None, &[XCODE_SELECT, "--print-path"])?;
    developer_dir(version, Some(&selected), Path::new(APPLICATIONS))
        .map(|dir| dir.display().to_string())
        .map_err(|failure| failure.message)
}

fn runs_xcode_tool(argv: &[String]) -> bool {
    argv.iter().any(|arg| arg.contains("__BAZEL_XCODE_"))
}

#[cfg(not(target_os = "macos"))]
fn xcode_env(
    vars: &Map<String, Value>,
    argv: &[String],
) -> Result<Vec<(&'static str, String)>, String> {
    if vars.contains_key("XCODE_VERSION_OVERRIDE") || runs_xcode_tool(argv) {
        return Err("the action needs Xcode, which only macOS has".to_owned());
    }
    Ok(Vec::new())
}

#[cfg(target_os = "macos")]
fn xcode_env(
    vars: &Map<String, Value>,
    argv: &[String],
) -> Result<Vec<(&'static str, String)>, String> {
    let mut env = Vec::new();
    let xcode_tool = runs_xcode_tool(argv);
    let developer_dir = match vars.get("XCODE_VERSION_OVERRIDE") {
        Some(version) => developer_dir_of(&text(version))?,
        None if xcode_tool => xcode_query(None, &[XCODE_SELECT, "--print-path"])?,
        None => return Ok(env),
    };
    let sdk = match (
        vars.get("APPLE_SDK_PLATFORM"),
        vars.get("APPLE_SDK_VERSION_OVERRIDE"),
    ) {
        (Some(platform), Some(version)) => Some(format!(
            "{}{}",
            text(platform).to_ascii_lowercase(),
            text(version)
        )),
        _ => xcode_tool.then(|| "macosx".to_owned()),
    };
    if let Some(sdk) = sdk {
        let query = [XCRUN, "--sdk", &sdk, "--show-sdk-path"];
        let sdkroot = xcode_query(Some(&developer_dir), &query)?;
        env.push(("SDKROOT", sdkroot));
    }
    if xcode_tool && !vars.contains_key("ZERO_AR_DATE") {
        env.push(("ZERO_AR_DATE", "1".to_owned()));
    }
    env.push(("DEVELOPER_DIR", developer_dir));
    Ok(env)
}

fn count(spec: &Map<String, Value>, key: &str) -> Result<usize, String> {
    spec.get(key)
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| format!("param_file.{key} is not a count"))
}

#[derive(Debug)]
pub struct Base(PathBuf);

impl Base {
    #[must_use]
    #[inline]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(windows)]
impl Drop for Base {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

#[cfg(windows)]
#[inline]
pub fn short_base(scratch: &Path) -> Result<Base, String> {
    let volume = scratch.ancestors().last().unwrap_or(scratch);
    create_unique_dir(volume, "dxr", &fs::DirBuilder::new())
        .map(Base)
        .map_err(|err| format!("create a directory in {}: {err}", volume.display()))
}

#[cfg(not(windows))]
#[inline]
pub fn short_base(scratch: &Path) -> Result<Base, String> {
    Ok(Base(scratch.to_path_buf()))
}

type Links = BTreeMap<PathBuf, PathBuf>;

// Why: Windows gives one of these for every file on a file system whose ids do not fit in 64 bits.
const NO_FILE_IDS: [u64; 2] = [0, u64::MAX];

#[derive(Debug, PartialEq, Eq)]
enum Link {
    To(PathBuf),
    SameFile((u64, u64)),
}

impl Link {
    fn made_for(source: &Path) -> io::Result<Self> {
        if cfg!(windows) && !source.is_dir() {
            identity_at(source).map(Self::SameFile)
        } else {
            fs::canonicalize(source).map(|target| Self::To(without_verbatim(&target)))
        }
    }

    fn found(entry: &fs::DirEntry) -> io::Result<Self> {
        if entry.file_type()?.is_symlink() {
            fs::read_link(entry.path()).map(|target| Self::To(without_verbatim(&target)))
        } else {
            identity_at(&entry.path()).map(Self::SameFile)
        }
    }

    fn is_surely(&self, other: &Self) -> bool {
        self == other && !matches!(self, Self::SameFile((_, id)) if NO_FILE_IDS.contains(id))
    }
}

#[derive(Debug)]
struct Sandbox {
    root: PathBuf,
    permissions: fs::Permissions,
}

impl Sandbox {
    fn clear(&self, links: &Links) -> io::Result<BTreeSet<PathBuf>> {
        let mut kept = BTreeSet::new();
        self.clear_dir(Path::new(""), links, &mut kept)?;
        Ok(kept)
    }

    fn clear_dir(&self, dir: &Path, links: &Links, kept: &mut BTreeSet<PathBuf>) -> io::Result<()> {
        let real = self.root.join(dir);
        if fs::metadata(&real)?.permissions() != self.permissions {
            fs::set_permissions(&real, self.permissions.clone())?;
        }
        let entries: Vec<_> = fs::read_dir(&real)?.collect::<Result<_, _>>()?;
        for entry in entries {
            let path = dir.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                let before = kept.len();
                self.clear_dir(&path, links, kept)?;
                if kept.len() == before {
                    fs::remove_dir(entry.path())?;
                }
                continue;
            }
            let is_input = match links.get(&path) {
                Some(source) => Link::found(&entry)?.is_surely(&Link::made_for(source)?),
                None => false,
            };
            if is_input {
                let _new = kept.insert(path);
            } else {
                remove_entry(&entry.path())?;
            }
        }
        Ok(())
    }

    fn restage(&self, inputs: &[Input], strip: bool) -> Result<(), String> {
        let kept = self
            .clear(&links_of(inputs))
            .map_err(|err| err.to_string())?;
        stage_inputs(inputs, &kept, &self.root, strip)
    }
}

#[derive(Debug)]
pub struct Sandboxes<'base> {
    base: &'base Path,
    made: AtomicUsize,
    idle: Mutex<Vec<Sandbox>>,
}

impl<'base> Sandboxes<'base> {
    #[must_use]
    #[inline]
    pub const fn new(base: &'base Path) -> Self {
        Self {
            base,
            made: AtomicUsize::new(0),
            idle: Mutex::new(Vec::new()),
        }
    }

    fn idle(&self) -> MutexGuard<'_, Vec<Sandbox>> {
        self.idle.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn staged(&self, inputs: &[Input], strip: bool) -> Result<Sandbox, String> {
        let used = self.idle().pop();
        // Why: a new sandbox stages every input again, so an error that still matters shows there.
        if let Some(sandbox) = used
            && sandbox.restage(inputs, strip).is_ok()
        {
            return Ok(sandbox);
        }
        let number = self.made.fetch_add(1, Ordering::Relaxed);
        let root = self.base.join(number.to_string());
        let permissions = fs::create_dir_all(&root)
            .and_then(|()| fs::metadata(&root))
            .map_err(|err| format!("{}: {err}", root.display()))?
            .permissions();
        stage_inputs(inputs, &BTreeSet::new(), &root, strip)?;
        Ok(Sandbox { root, permissions })
    }
}

fn staged_program(root: &Path, program: &str) -> PathBuf {
    let staged = root.join(program);
    let mut exe = staged.clone().into_os_string();
    exe.push(env::consts::EXE_SUFFIX);
    [staged, PathBuf::from(exe)]
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(program))
}

#[cfg(unix)]
fn program_command(root: &Path, program: &str) -> Command {
    let mut command = Command::new(staged_program(root, program));
    let _named = std::os::unix::process::CommandExt::arg0(&mut command, program);
    command
}

#[cfg(not(unix))]
fn program_command(root: &Path, program: &str) -> Command {
    Command::new(staged_program(root, program))
}

#[cfg(windows)]
fn system_env() -> impl Iterator<Item = (&'static str, OsString)> {
    ["SYSTEMDRIVE", "SYSTEMROOT"]
        .into_iter()
        .filter_map(|key| env::var_os(key).map(|value| (key, value)))
}

#[cfg(not(windows))]
fn system_env() -> [(&'static str, OsString); 0] {
    []
}

fn other_host(root: &Path) -> Result<[(&'static str, OsString); 4], String> {
    let home = root.join("home");
    fs::create_dir_all(&home).map_err(|err| format!("{}: {err}", home.display()))?;
    Ok([
        ("HOME", home.into_os_string()),
        ("LANG", OsString::from("C.UTF-8")),
        ("TZ", OsString::from("Pacific/Kiritimati")),
        ("USER", OsString::from("replay")),
    ])
}

struct Input {
    exec_path: String,
    runfile: String,
    source: Option<PathBuf>,
}

fn inputs_of(
    action: &Value,
    staged: &str,
    surroundings: &Surroundings<'_>,
) -> Result<Vec<Input>, String> {
    let source_of = |exec_path: &str| {
        let source = dx_testing_base::rlocation(&format!("{staged}/{exec_path}"))
            .map_err(|err| err.to_string())?;
        match *surroundings {
            Surroundings::MovedRepositories(dir) if exec_path.starts_with("external/") => {
                let copy = dir.join(exec_path);
                copy_input(&source, &copy).map_err(|err| format!("copy {exec_path}: {err}"))?;
                Ok::<PathBuf, String>(copy)
            }
            _ => Ok(source),
        }
    };
    list(&action["inputs"])
        .iter()
        .map(|input| {
            let exec_path = text(&input[0]);
            let source = if flag(&input[3]) {
                None
            } else {
                Some(source_of(&exec_path)?)
            };
            Ok(Input {
                exec_path,
                runfile: text(&input[1]),
                source,
            })
        })
        .collect()
}

// Why: whether a directory is staged as one link depends on the order of the inputs inside it, so those are staged again.
fn links_of(inputs: &[Input]) -> Links {
    let sorted: BTreeMap<&Path, Option<&PathBuf>> = inputs
        .iter()
        .map(|input| (Path::new(&input.exec_path), input.source.as_ref()))
        .collect();
    let mut links = Links::new();
    let mut outer = None;
    for (path, source) in sorted {
        if let Some(around) = outer.filter(|around| path.starts_with(around)) {
            let _nested = links.remove(around);
            continue;
        }
        outer = Some(path);
        if let Some(source) = source.filter(|_source| path.starts_with("external")) {
            let _new = links.insert(path.to_path_buf(), source.clone());
        }
    }
    links
}

fn stage_inputs(
    inputs: &[Input],
    kept: &BTreeSet<PathBuf>,
    root: &Path,
    strip: bool,
) -> Result<(), String> {
    for input in inputs {
        let path = mapped(&input.exec_path, strip);
        if kept.contains(Path::new(&path)) {
            continue;
        }
        let dest = root.join(&path);
        match &input.source {
            Some(source) => stage_input(&input.exec_path, source, &dest),
            None => stage_link(&input.runfile, &dest),
        }
        .map_err(|err| format!("stage {path}: {err}"))?;
    }
    Ok(())
}

#[inline]
pub fn replay(
    action: &Value,
    manifest: &Value,
    sandboxes: &Sandboxes<'_>,
    surroundings: &Surroundings<'_>,
) -> Result<Outputs, String> {
    let staged = text(&manifest["staged"]);
    let analyzed = argv_of(action);
    let is_mapped_late = is_mapped_at_execution(action, |path| {
        dx_testing_base::rlocation(&format!("{staged}/{path}")).map_err(|err| err.to_string())
    })?;
    let strip = is_mapped_late || is_path_mapped(&analyzed, &action["outputs"]);
    let argv = if is_mapped_late {
        analyzed
            .iter()
            .map(|arg| String::from_utf8_lossy(&config_stripped(arg.as_bytes())).into_owned())
            .collect()
    } else {
        analyzed
    };
    let sandbox = sandboxes.staged(&inputs_of(action, &staged, surroundings)?, strip)?;
    let replayed = stage_trees(action, &manifest["tools"], &sandbox.root, strip)
        .and_then(|()| run_in(&sandbox.root, action, argv, strip, surroundings));
    sandboxes.idle().push(sandbox);
    replayed
}

fn run_in(
    root: &Path,
    action: &Value,
    argv: Vec<String>,
    strip: bool,
    surroundings: &Surroundings<'_>,
) -> Result<Outputs, String> {
    let outputs: Vec<(String, String)> = list(&action["outputs"])
        .iter()
        .map(|out| {
            let exec_path = text(&out[0]);
            let path = mapped(&exec_path, strip);
            (exec_path, path)
        })
        .collect();
    for (declared, (_, out)) in list(&action["outputs"]).iter().zip(&outputs) {
        let path = root.join(out);
        let is_directory = flag(&declared[1]);
        if let Some(dir) = path.ancestors().nth(usize::from(!is_directory)) {
            fs::create_dir_all(dir).map_err(|err| format!("{out}: {err}"))?;
        }
    }
    let argv = with_files_of_trees(root, &text(&action["mnemonic"]), argv)
        .map_err(|err| format!("list the files of the trees: {err}"))?;
    if text(&action["mnemonic"]) == "Clippy" {
        experiment(root, action, &argv)?;
    }
    let (program, rest) = argv.split_first().ok_or("empty argv")?;
    let mut command = program_command(root, program);
    let tmp = root.join("tmp");
    fs::create_dir_all(&tmp).map_err(|err| format!("{}: {err}", tmp.display()))?;
    let _unused = command
        .current_dir(root)
        .env_clear()
        .envs(system_env())
        .envs(["TMPDIR", "TMP", "TEMP"].map(|key| (key, &tmp)));
    if matches!(surroundings, Surroundings::OtherHost) {
        let _other = command.envs(other_host(root)?);
    }
    match action["param_file"].as_object() {
        Some(spec) => {
            let head = count(spec, "head")?;
            let tail = count(spec, "tail")?;
            let body_len = rest
                .len()
                .checked_sub(head + tail)
                .ok_or("argv is shorter than its param file frame")?;
            let (before, remainder) = rest.split_at(head);
            let (body, after) = remainder.split_at(body_len);
            fs::write(root.join("replay.params"), body.join("\n"))
                .map_err(|err| format!("write params: {err}"))?;
            let prefix = spec.get("prefix").map_or_else(String::new, text);
            let _framed = command
                .args(before)
                .arg(format!("{prefix}replay.params"))
                .args(after);
        }
        None => {
            let _args = command.args(rest);
        }
    }
    let no_vars = Map::new();
    let vars = action["env"].as_object().unwrap_or(&no_vars);
    let _env = command.envs(vars.iter().map(|(key, value)| (key, text(value))));
    let _xcode = command.envs(xcode_env(vars, &argv)?);
    let _ran =
        run_checked(&mut command, dx_test_wait::time_left()).map_err(|err| err.to_string())?;
    let mut written = Outputs::new();
    for (exec_path, out) in outputs {
        read_output(&root.join(&out), exec_path, &mut written)
            .map_err(|err| format!("{out}: {err}"))?;
    }
    Ok(written)
}

fn say(line: &str) {
    drop(io::Write::write_all(
        &mut io::stderr(),
        format!("EXP {line}\n").as_bytes(),
    ));
}

fn sum_of(path: &Path) -> String {
    fs::read(path).map_or_else(
        |err| format!("{err}"),
        |bytes| {
            let sum = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, &byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
            });
            format!("{sum:016x} of {} bytes", bytes.len())
        },
    )
}

fn execroot() -> Option<PathBuf> {
    let srcdir = PathBuf::from(env::var_os("TEST_SRCDIR")?);
    let found = srcdir
        .ancestors()
        .find(|dir| dir.parent().is_some_and(|up| up.ends_with("execroot")))?;
    Some(found.to_path_buf())
}

#[derive(Debug, Clone, Copy)]
struct Variant {
    name: &'static str,
    host: bool,
    everything: bool,
    params: bool,
    deps: bool,
}

const VARIANTS: [Variant; 4] = [
    Variant {
        name: "same",
        host: true,
        everything: false,
        params: true,
        deps: false,
    },
    Variant {
        name: "whole environment",
        host: false,
        everything: true,
        params: true,
        deps: false,
    },
    Variant {
        name: "no params file",
        host: false,
        everything: false,
        params: false,
        deps: false,
    },
    Variant {
        name: "deps",
        host: true,
        everything: false,
        params: true,
        deps: true,
    },
];

fn experiment(root: &Path, action: &Value, argv: &[String]) -> Result<(), String> {
    let failed = |err: io::Error| err.to_string();
    let no_vars = Map::new();
    let vars = action["env"].as_object().unwrap_or(&no_vars);
    let real = execroot();
    say(&format!(
        "vars {vars:?} param_file {:?} argv {argv:?}",
        action["param_file"]
    ));
    say(&format!("replay root {} real {real:?}", root.display()));
    let conf = argv
        .iter()
        .find(|arg| arg.ends_with("/.clippy.toml"))
        .cloned()
        .unwrap_or_default();
    let emitted = argv
        .iter()
        .find_map(|arg| arg.strip_prefix("--emit=metadata="))
        .unwrap_or_default()
        .to_owned();
    let dir = Path::new(&emitted)
        .parent()
        .and_then(Path::to_str)
        .unwrap_or_default()
        .to_owned();
    let bare = Path::new(&emitted)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned();
    for (at, cwd) in [("sandbox", Some(root.to_path_buf())), ("execroot", real)] {
        let Some(cwd) = cwd else { continue };
        say(&format!(
            "{at} canonical cwd {:?} external {:?} conf {:?} lib {:?} bytes {} built {}",
            fs::canonicalize(&cwd),
            fs::canonicalize(cwd.join("external")),
            fs::canonicalize(cwd.join(&conf)),
            fs::canonicalize(cwd.join("rust/tests/fixtures/clippy_long_type/lib.rs")),
            sum_of(&cwd.join("rust/tests/fixtures/clippy_long_type/lib.rs")),
            sum_of(&cwd.join(&emitted)),
        ));
        for variant in VARIANTS {
            let out = cwd.join("dxexp");
            fs::create_dir_all(out.join("_rustc/diagnostics")).map_err(failed)?;
            let mut words: Vec<String> =
                argv.iter().map(|arg| arg.replace(&dir, "dxexp")).collect();
            if variant.deps {
                words.push("--emit=dep-info=dxexp/lib.d".to_owned());
            }
            let (program, rest) = words.split_first().ok_or("empty argv")?;
            let split = rest
                .iter()
                .position(|arg| arg == "--")
                .and_then(|at_dashes| at_dashes.checked_add(2))
                .ok_or("no dashes")?;
            let (head, body) = rest.split_at(split);
            fs::write(cwd.join("dxexp.params"), body.join("\n")).map_err(failed)?;
            let mut command = program_command(&cwd, program);
            let _set = command
                .current_dir(&cwd)
                .env_clear()
                .envs(system_env())
                .envs(["TMPDIR", "TMP", "TEMP"].map(|key| (key, &out)));
            if variant.everything {
                let _all = command.envs(env::vars_os());
            }
            if variant.host {
                let _other = command.envs(other_host(&out)?);
            }
            let _args = (if variant.params {
                command.args(head).arg("@dxexp.params")
            } else {
                command.args(rest)
            })
            .envs(vars.iter().map(|(key, value)| (key, text(value))));
            let ran = run_checked(&mut command, dx_test_wait::time_left());
            say(&format!(
                "{at} {}: {} {}",
                variant.name,
                sum_of(&out.join(&bare)),
                ran.err().map(|err| err.to_string()).unwrap_or_default(),
            ));
            say(&format!(
                "deps {}",
                fs::read_to_string(out.join("lib.d"))
                    .unwrap_or_default()
                    .lines()
                    .filter(|line| line.ends_with(':') || line.starts_with('#'))
                    .collect::<Vec<_>>()
                    .join(" "),
            ));
            drop(fs::remove_dir_all(&out));
        }
    }
    Ok(())
}

fn config_stripped(bytes: &[u8]) -> Vec<u8> {
    const OUT: &[u8] = b"bazel-out/";
    let mut stripped = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some(at) = rest.windows(OUT.len()).position(|window| window == OUT) {
        let (head, tail) = rest.split_at(at + OUT.len());
        stripped.extend_from_slice(head);
        rest = tail;
        if let Some(end) = rest
            .iter()
            .position(|&byte| byte == b'/' || byte.is_ascii_whitespace())
            .filter(|&end| rest.get(end) == Some(&b'/'))
        {
            stripped.extend_from_slice(b"cfg");
            rest = rest.split_at(end).1;
        }
    }
    stripped.extend_from_slice(rest);
    stripped
}

#[must_use]
#[inline]
pub fn same_output(expected: &[u8], replayed: &[u8]) -> bool {
    expected == replayed || config_stripped(expected) == config_stripped(replayed)
}

#[must_use]
#[inline]
pub fn different(
    [expected, replayed]: &[Outputs; 2],
    same: impl Fn(&[u8], &[u8]) -> bool,
) -> Vec<&String> {
    let paths: BTreeSet<&String> = expected.keys().chain(replayed.keys()).collect();
    paths
        .into_iter()
        .filter(|path| {
            !matches!(
                (expected.get(*path), replayed.get(*path)),
                (Some(left), Some(right)) if same(left, right)
            )
        })
        .collect()
}

#[inline]
pub fn keep_pair(
    dir: &Path,
    path: &str,
    sides: [&str; 2],
    outputs: &[Outputs; 2],
) -> Result<(), String> {
    let name = Path::new(path).file_name().unwrap_or_default();
    for (side, files) in sides.into_iter().zip(outputs) {
        let Some(bytes) = files.get(path) else {
            continue;
        };
        let kept = dir.join(side);
        fs::create_dir_all(&kept)
            .and_then(|()| fs::write(kept.join(name), bytes))
            .map_err(|err| format!("{}: {err}", kept.display()))?;
    }
    Ok(())
}

#[inline]
pub fn staged_outputs(action: &Value, manifest: &Value) -> Result<Outputs, String> {
    let staged = text(&manifest["staged"]);
    let mut written = Outputs::new();
    for out in list(&action["outputs"]) {
        let exec_path = text(&out[0]);
        let path = dx_testing_base::rlocation(&format!("{staged}/{exec_path}"))
            .map_err(|err| err.to_string())?;
        read_output(&path, exec_path, &mut written)
            .map_err(|err| format!("{}: {err}", path.display()))?;
    }
    Ok(written)
}

#[inline]
pub fn run_each<T: Send>(workers: usize, count: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let workers = workers.min(count);
    let next = AtomicUsize::new(workers);
    let done = Mutex::new(Vec::with_capacity(count));
    let take = |first: usize| {
        let mut job = first;
        while job < count {
            let result = work(job);
            done.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((job, result));
            job = next.fetch_add(1, Ordering::Relaxed);
        }
    };
    let take = &take;
    thread::scope(|scope| {
        for first in 0..workers {
            let _running = scope.spawn(move || take(first));
        }
    });
    let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.sort_unstable_by_key(|(job, _)| *job);
    done.into_iter().map(|(_, result)| result).collect()
}
