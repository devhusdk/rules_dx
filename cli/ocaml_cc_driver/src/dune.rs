use alloc::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::Error;
use std::path::Path;
use std::process::Command;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Bootstrap {
        output: String,
        source: String,
    },
    Build {
        dune: String,
        output: String,
        target: String,
        workspace: String,
    },
    Library {
        archives: Vec<(String, String)>,
        dune: String,
        package: String,
        stubs: Option<String>,
        stubs_name: String,
        tree: String,
        workspace: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Request {
    pub jobs: String,
    pub ocaml_bin: String,
    pub step: Step,
}

struct Scratch(tempfile::TempDir);

impl Scratch {
    fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        make_writable(self.0.path());
    }
}

fn flags(args: &[String]) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        let name = flag
            .strip_prefix("--")
            .ok_or_else(|| format!("unexpected argument '{flag}'"))?;
        let value = iter
            .next()
            .ok_or_else(|| format!("--{name} wants a value"))?;
        found
            .entry(name.to_owned())
            .or_default()
            .push(value.clone());
    }
    Ok(found)
}

fn one(found: &BTreeMap<String, Vec<String>>, name: &str) -> Result<String, String> {
    found
        .get(name)
        .and_then(|values| values.first())
        .cloned()
        .ok_or_else(|| format!("--{name} is required"))
}

fn pairs(
    found: &BTreeMap<String, Vec<String>>,
    name: &str,
) -> Result<Vec<(String, String)>, String> {
    found
        .get(name)
        .into_iter()
        .flatten()
        .map(|value| {
            value
                .split_once('=')
                .map(|(from, to)| (from.to_owned(), to.to_owned()))
                .ok_or_else(|| format!("--{name} wants FROM=TO, got '{value}'"))
        })
        .collect()
}

pub(crate) fn parse(args: &[String]) -> Result<Request, String> {
    let (mode, rest) = args.split_first().ok_or("a mode is required")?;
    let found = flags(rest)?;
    let step = match mode.as_str() {
        "bootstrap" => Step::Bootstrap {
            output: one(&found, "output")?,
            source: one(&found, "source")?,
        },
        "build" => Step::Build {
            dune: one(&found, "dune")?,
            output: one(&found, "output")?,
            target: one(&found, "target")?,
            workspace: one(&found, "workspace")?,
        },
        "library" => Step::Library {
            archives: pairs(&found, "archive")?,
            dune: one(&found, "dune")?,
            package: one(&found, "package")?,
            stubs: found.get("stubs").and_then(|value| value.first()).cloned(),
            stubs_name: one(&found, "stubs-name")?,
            tree: one(&found, "tree")?,
            workspace: one(&found, "workspace")?,
        },
        other => return Err(format!("unknown mode '{other}'")),
    };
    Ok(Request {
        jobs: one(&found, "jobs")?,
        ocaml_bin: one(&found, "ocaml-bin")?,
        step,
    })
}

pub(crate) fn without_vendored_dirs(text: &str) -> Option<String> {
    if !text.lines().any(|line| line.starts_with("(vendored_dirs")) {
        return None;
    }
    Some(
        text.lines()
            .filter(|line| !line.starts_with("(vendored_dirs"))
            .map(|line| format!("{line}\n"))
            .collect(),
    )
}

fn io(context: &str, error: &Error) -> String {
    format!("{context}: {error}")
}

#[cfg(unix)]
fn add_write(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    if let Ok(meta) = fs::symlink_metadata(path)
        && !meta.file_type().is_symlink()
    {
        let mut permissions = meta.permissions();
        permissions.set_mode(permissions.mode() | 0o700);
        if let Err(error) = fs::set_permissions(path, permissions) {
            eprintln!("cannot make {} writable: {error}", path.display());
        }
    }
}

#[cfg(not(unix))]
fn add_write(_path: &Path) {}

fn make_writable(path: &Path) {
    add_write(path);
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.is_dir()
        && let Ok(entries) = fs::read_dir(path)
    {
        for entry in entries.flatten() {
            make_writable(&entry.path());
        }
    }
}

pub(crate) fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    let meta = fs::metadata(from).map_err(|error| io(&from.display().to_string(), &error))?;
    if meta.is_dir() {
        fs::create_dir_all(to).map_err(|error| io(&to.display().to_string(), &error))?;
        add_write(to);
        for entry in fs::read_dir(from).map_err(|error| io(&from.display().to_string(), &error))? {
            let child = entry.map_err(|error| io(&from.display().to_string(), &error))?;
            copy_tree(&child.path(), &to.join(child.file_name()))?;
        }
    } else {
        if to.exists() {
            make_writable(to);
            fs::remove_file(to).map_err(|error| io(&to.display().to_string(), &error))?;
        }
        let _unused1 = fs::copy(from, to).map_err(|error| io(&to.display().to_string(), &error))?;
        add_write(to);
    }
    Ok(())
}

fn scratch_dir() -> Result<Scratch, String> {
    tempfile::Builder::new()
        .prefix("dx_dune.")
        .tempdir()
        .map(Scratch)
        .map_err(|error| io("scratch directory", &error))
}

fn run(
    program: &Path,
    args: &[&str],
    dir: &Path,
    env: &BTreeMap<String, String>,
) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env_clear()
        .envs(env)
        .status()
        .map_err(|error| io(&program.display().to_string(), &error))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{} failed with {status}", program.display()))
    }
}

pub(crate) fn expand_root(
    vars: impl Iterator<Item = (String, String)>,
    root: &Path,
) -> BTreeMap<String, String> {
    let root_text = root.to_string_lossy();
    vars.map(|(key, value)| (key, value.replace("$ROOT", &root_text)))
        .collect()
}

pub(crate) fn encode_prefix(path: &Path) -> String {
    path.to_string_lossy()
        .replace('%', "%#")
        .replace('=', "%+")
        .replace(':', "%.")
}

// The compiler rewrites the scratch and exec roots in every path it records, so outputs do not vary with them.
pub(crate) fn path_prefix_map(root: &Path, scratch: &Path) -> String {
    format!(
        "/dx/scratch={}:/dx/root={}",
        encode_prefix(scratch),
        encode_prefix(root)
    )
}

// The same remap for C objects, whose debug info records the build directory.
pub(crate) fn c_prefix_flags(root: &Path, scratch: &Path) -> String {
    format!(
        " -ffile-prefix-map={}=/dx/scratch -ffile-prefix-map={}=/dx/root",
        scratch.display(),
        root.display()
    )
}

// Never an rpath: a relative one resolves against the cwd, an absolute one names the sandbox.
pub(crate) fn mkexe_command(mkexe: &str, lib: &Path, static_dir: Option<&Path>) -> String {
    match static_dir {
        // Only the static dir is on the search path, so -lzstd cannot resolve to the shared library.
        // macOS ld otherwise prefers a dylib found in an earlier directory.
        Some(dir) if cfg!(target_os = "macos") => {
            format!("{mkexe} -Wl,-search_paths_first -L{}", dir.display())
        }
        Some(dir) => format!("{mkexe} -L{}", dir.display()),
        None if cfg!(target_os = "macos") => mkexe.to_owned(),
        None => format!("{mkexe} -L{}", lib.display()),
    }
}

fn step_env(
    root: &Path,
    scratch: &Path,
    ocaml_bin: &Path,
) -> Result<BTreeMap<String, String>, String> {
    let mut env = expand_root(env::vars(), root);
    let home = scratch.join("home");
    let tmp = scratch.join("tmp");
    for dir in [&home, &tmp] {
        fs::create_dir_all(dir).map_err(|error| io(&dir.display().to_string(), &error))?;
    }
    let set = |map: &mut BTreeMap<String, String>, key: &str, value: &Path| {
        let _unused2 = map.insert(key.to_owned(), value.to_string_lossy().into_owned());
    };
    let _unused3 = env.insert("DUNE_CACHE".to_owned(), "disabled".to_owned());
    let _unused6 = env.insert(
        "BUILD_PATH_PREFIX_MAP".to_owned(),
        path_prefix_map(root, scratch),
    );
    if let Some(cc) = env.get_mut("CONDA_OCAML_CC") {
        cc.push_str(&c_prefix_flags(root, scratch));
    }
    set(&mut env, "HOME", &home);
    set(&mut env, "XDG_CACHE_HOME", &home.join(".cache"));
    set(&mut env, "XDG_CONFIG_HOME", &home.join(".config"));
    set(&mut env, "XDG_DATA_HOME", &home.join(".local"));
    set(&mut env, "TMPDIR", &tmp);
    let lib_dir = ocaml_bin.join("../lib");
    let lib = fs::canonicalize(&lib_dir).unwrap_or(lib_dir);
    let mkexe = env.get("CONDA_OCAML_MKEXE").cloned().unwrap_or_default();
    let mut static_dir = None;
    // The zstd-static package puts libzstd.a next to the shared library. Link it in, so the
    // outputs need no libzstd.so on the host and carry no rpath to find one.
    let zstd = lib.join("libzstd.a");
    if zstd.is_file() {
        let dir = scratch.join("static");
        fs::create_dir_all(&dir).map_err(|error| io("static", &error))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&zstd, dir.join("libzstd.a"))
            .map_err(|error| io("libzstd.a", &error))?;
        static_dir = Some(dir);
    }
    if !cfg!(target_os = "macos") {
        // Bytecode run inside the action finds libzstd here; the outputs carry no rpath.
        let search = match env.get("LD_LIBRARY_PATH") {
            Some(old) if !old.is_empty() => format!("{}:{old}", lib.display()),
            _ => lib.display().to_string(),
        };
        let _unused7 = env.insert("LD_LIBRARY_PATH".to_owned(), search);
    }
    let _unused4 = env.insert(
        "CONDA_OCAML_MKEXE".to_owned(),
        mkexe_command(&mkexe, &lib, static_dir.as_deref()),
    );
    Ok(env)
}

fn require_file(path: &Path, message: &str) -> Result<(), String> {
    if path.is_file() {
        Ok(())
    } else {
        Err(format!("ocaml_dune_library: {} {message}", path.display()))
    }
}

fn build_library(
    root: &Path,
    dir: &Path,
    env: &BTreeMap<String, String>,
    jobs: &str,
    dune: &str,
    package: &str,
) -> Result<(), String> {
    let dune_file = dir.join("dune");
    let vendored = fs::read_to_string(&dune_file)
        .ok()
        .and_then(|text| without_vendored_dirs(&text));
    let install = format!("@{package}/install");
    let args: Vec<&str> = if let Some(text) = vendored {
        fs::write(&dune_file, text).map_err(|error| io("dune", &error))?;
        vec!["build", "--display=quiet", "-j", jobs, &install]
    } else {
        vec![
            "build",
            "--display=quiet",
            "-j",
            jobs,
            "-p",
            package,
            "@install",
        ]
    };
    run(&root.join(dune), &args, dir, env)
}

fn install_library(
    root: &Path,
    lib: &Path,
    stubs: Option<&str>,
    stubs_name: &str,
    tree: &str,
    archives: &[(String, String)],
) -> Result<(), String> {
    let built = lib.join(stubs_name);
    match stubs {
        Some(output) => {
            require_file(
                &built,
                "was not built; stubs = True needs the package's C stubs",
            )?;
            copy_tree(&built, &root.join(output))?;
        }
        None if built.is_file() => {
            return Err(format!(
                "ocaml_dune_library: {} holds C stubs; set stubs = True to link them",
                built.display()
            ));
        }
        None => {}
    }
    for archive in archives {
        require_file(
            &lib.join(&archive.0),
            "was not built; set library = to the dune (name) of the library",
        )?;
    }
    copy_tree(lib, &root.join(tree))?;
    for archive in archives {
        copy_tree(&lib.join(&archive.0), &root.join(&archive.1))?;
    }
    Ok(())
}

pub(crate) fn execute(request: &Request) -> Result<(), String> {
    let root = env::current_dir().map_err(|error| io("current directory", &error))?;
    let scratch = scratch_dir()?;
    let ocaml_bin = root.join(&request.ocaml_bin);
    let env = step_env(&root, scratch.path(), &ocaml_bin)?;
    let jobs = request.jobs.as_str();
    match &request.step {
        &Step::Bootstrap {
            ref source,
            ref output,
        } => {
            let dir = scratch.path().join("dune");
            copy_tree(&root.join(source), &dir)?;
            run(
                &ocaml_bin.join("ocaml"),
                &["boot/bootstrap.ml", "-j", jobs],
                &dir,
                &env,
            )?;
            copy_tree(&dir.join("_boot/dune.exe"), &root.join(output))
        }
        &Step::Build {
            ref workspace,
            ref dune,
            ref target,
            ref output,
        } => {
            let dir = scratch.path().join("ws");
            copy_tree(&root.join(workspace), &dir)?;
            let goal = format!("./{target}");
            run(
                &root.join(dune),
                &["build", "--release", "--display=quiet", "-j", jobs, &goal],
                &dir,
                &env,
            )?;
            copy_tree(&dir.join("_build/default").join(target), &root.join(output))
        }
        &Step::Library {
            ref archives,
            ref dune,
            ref package,
            ref stubs,
            ref stubs_name,
            ref tree,
            ref workspace,
        } => {
            let dir = scratch.path().join("ws");
            copy_tree(&root.join(workspace), &dir)?;
            build_library(&root, &dir, &env, jobs, dune, package)?;
            install_library(
                &root,
                &dir.join("_build/install/default/lib").join(package),
                stubs.as_deref(),
                stubs_name,
                tree,
                archives,
            )
        }
    }
}

pub(crate) fn run_from_args(args: &[String]) -> Result<i32, String> {
    execute(&parse(args)?)?;
    Ok(0)
}
