use crate::msvc;
use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;
use dx_atomic_fs::path_io::{read_file_if_exists, read_reason};
use dx_os_sys_core::fs::link_file;
use dx_path_core::without_verbatim;
use dx_process_core::lifecycle::{Exit, run_command_streamed_clean_env};
use dx_tool_sys::fs::make_writable;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{Error, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const FIXED_LIBRARY_DEFAULT: [&str; 2] = [
    "-set-runtime-default",
    "standard_library_default=/dx/root/lib/ocaml",
];

const EMPTY_ARCHIVE: &[u8] = b"!<arch>\n";

const PROJECT: &str = "dune-project";

const REMAP_CMT: &str = "let remap = Location.rewrite_absolute_path

let magic_offset text =
  let magic = Config.cmt_magic_number in
  let length = String.length magic in
  let rec find from =
    if String.sub text from length = magic then from else find (from + 1)
  in
  find 0

let rewrite file =
  let cmt = Cmt_format.read_cmt file in
  let paths = cmt.Cmt_format.cmt_loadpath in
  let cmt =
    { cmt with
      Cmt_format.cmt_args = Array.map remap cmt.Cmt_format.cmt_args
    ; cmt_loadpath =
        { Load_path.visible = List.map remap paths.Load_path.visible
        ; hidden = List.map remap paths.Load_path.hidden
        }
    }
  in
  let text = In_channel.with_open_bin file In_channel.input_all in
  let interface = String.sub text 0 (magic_offset text) in
  Out_channel.with_open_bin file (fun channel ->
    output_string channel interface;
    output_string channel Config.cmt_magic_number;
    Compression.output_value channel (cmt : Cmt_format.cmt_infos))

let () =
  In_channel.with_open_text Sys.argv.(1) In_channel.input_lines
  |> List.iter rewrite
";

const STANDARD_META: &[u8] = b"version = \"[distributed with OCaml]\"\nrequires = \"\"\n";

const STANDARD_PACKAGES: [&str; 2] = ["bytes", "seq"];

const TOOLS: &str = "_bin";

const WORKSPACE: &str = "dune-workspace";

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
        optional: Vec<String>,
        package: String,
        shared: Vec<(String, String)>,
        shell: Option<String>,
        stubs: Vec<(String, String)>,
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

pub(crate) struct Scratch {
    dir: tempfile::TempDir,
    path: PathBuf,
}

impl Scratch {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        make_writable(self.dir.path());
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
            optional: found.get("optional").cloned().unwrap_or_default(),
            package: one(&found, "package")?,
            shared: pairs(&found, "shared")?,
            shell: found
                .get("shell")
                .and_then(|values| values.first())
                .cloned(),
            stubs: pairs(&found, "stubs")?,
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
            .fold(String::new(), |mut out, line| {
                writeln!(out, "{line}").unwrap_or_default();
                out
            }),
    )
}

fn io(context: &str, error: &Error) -> String {
    format!("{context}: {error}")
}

pub(crate) fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    dx_tool_sys::tree::copy(from, to).map_err(|error| error.to_string())?;
    make_writable(to);
    Ok(())
}

pub(crate) fn scratch_in(parent: &Path) -> Result<Scratch, String> {
    let dir = tempfile::Builder::new()
        .prefix("dx_dune.")
        .tempdir_in(parent)
        .map_err(|error| io("scratch directory", &error))?;
    let path = fs::canonicalize(dir.path())
        .map(|path| without_verbatim(&path))
        .map_err(|error| io(&dir.path().display().to_string(), &error))?;
    Ok(Scratch { dir, path })
}

fn run(
    program: &Path,
    args: &[&str],
    dir: &Path,
    env: &BTreeMap<String, String>,
) -> Result<(), String> {
    let exit = run_command_streamed_clean_env(
        Command::new(program)
            .args(args)
            .current_dir(dir)
            .env_clear()
            .envs(env),
    )
    .map_err(|error| io(&program.display().to_string(), &error))?;
    match exit {
        Exit::Code(0) => Ok(()),
        Exit::Code(code) => Err(format!(
            "{} failed with exit code {code}",
            program.display()
        )),
        Exit::Signal(signal) => Err(format!("{} failed with signal {signal}", program.display())),
        _ => Err(format!("{} failed", program.display())),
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

fn executable(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

fn real_compiler(root: &Path, ocaml_bin: &Path) -> Result<PathBuf, String> {
    let compiler = root.join(ocaml_bin).join(executable("ocamlopt.opt"));
    fs::canonicalize(&compiler)
        .map(|path| without_verbatim(&path))
        .map_err(|error| io(&compiler.display().to_string(), &error))
}

pub(crate) fn path_prefixes(
    root: &Path,
    scratch: &Path,
    ocaml_bin: &Path,
) -> Result<Vec<(String, PathBuf)>, String> {
    let real = real_compiler(root, ocaml_bin)?;
    let mut prefixes = vec![
        ("/dx/root".to_owned(), root.to_owned()),
        ("/dx/scratch".to_owned(), scratch.to_owned()),
    ];
    if let (Some(real_tree), Some(tree)) =
        (real.parent().and_then(Path::parent), ocaml_bin.parent())
    {
        let mapped = format!("/dx/root/{}", tree.display());
        let literal = root.join(tree.components().collect::<PathBuf>());
        if literal != real_tree {
            prefixes.push((mapped.clone(), literal));
        }
        prefixes.push((mapped, real_tree.to_owned()));
    }
    Ok(prefixes)
}

pub(crate) fn path_prefix_map(prefixes: &[(String, PathBuf)]) -> String {
    prefixes
        .iter()
        .map(|(to, from)| format!("{to}={}", encode_prefix(from)))
        .collect::<Vec<_>>()
        .join(":")
}

pub(crate) fn c_prefix_flags(flag: &str, prefixes: &[(String, PathBuf)]) -> String {
    prefixes
        .iter()
        .fold(String::new(), |mut flags, (to, from)| {
            write!(flags, " {flag}={}={to}", from.display()).unwrap_or_default();
            flags
        })
}

pub(crate) fn output_prefixes(root: &Path, command: &str) -> Vec<(String, PathBuf)> {
    let outputs = root.join("bazel-out");
    let start = format!("{}/", outputs.display());
    command
        .split(&start)
        .skip(1)
        .filter_map(|rest| rest.split_once("/bin/"))
        .filter(|(configuration, _)| !configuration.contains(['/', ' ']))
        .map(|(configuration, _)| outputs.join(configuration).join("bin"))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|from| ("/dx/root/bazel-out/bin".to_owned(), from))
        .collect()
}

pub(crate) fn mkexe_command(mkexe: &str, lib: &Path, static_dir: Option<&Path>) -> String {
    match static_dir {
        Some(dir) if cfg!(target_os = "macos") => {
            format!("{mkexe} -Wl,-search_paths_first -L{}", dir.display())
        }
        Some(dir) => format!("{mkexe} -L{}", dir.display()),
        None if cfg!(target_os = "macos") => mkexe.to_owned(),
        None => format!("{mkexe} -L{}", lib.display()),
    }
}

fn static_zstd(scratch: &Path, lib: &Path) -> Result<PathBuf, String> {
    let dir = scratch.join("static");
    fs::create_dir_all(&dir).map_err(|error| io("static", &error))?;
    let archive = lib.join("zstd_static.lib");
    let _bytes = fs::copy(&archive, dir.join("zstd.lib"))
        .map_err(|error| io(&archive.display().to_string(), &error))?;
    Ok(dir)
}

pub(crate) fn msvc_env(
    env: &mut BTreeMap<String, String>,
    prefixes: &[(String, PathBuf)],
    tmp: &Path,
    shell: &str,
    static_dir: &Path,
) {
    if let Some(compiler) = env.get_mut(msvc::COMPILER) {
        compiler.push_str(&c_prefix_flags("/clang:-ffile-prefix-map", prefixes));
    }
    if let Some(path) = env.get_mut("PATH") {
        *path = msvc::backslashes(Path::new(path.as_str()));
    }
    if let Some(lib) = env.get_mut("LIB") {
        *lib = format!("{};{lib}", static_dir.display());
    }
    for name in ["TEMP", "TMP"] {
        let _inherited = env.insert(name.to_owned(), tmp.to_string_lossy().into_owned());
    }
    let _unset = env.insert("COMSPEC".to_owned(), shell.to_owned());
}

fn step_env(
    root: &Path,
    scratch: &Path,
    ocaml_bin: &Path,
) -> Result<BTreeMap<String, String>, String> {
    let prefixes = path_prefixes(root, scratch, ocaml_bin)?;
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
        path_prefix_map(&prefixes),
    );
    if let Some(cc) = env.get_mut("CONDA_OCAML_CC") {
        let mut c_prefixes = prefixes.clone();
        c_prefixes.extend(output_prefixes(root, cc));
        cc.push_str(&c_prefix_flags("-ffile-prefix-map", &c_prefixes));
    }
    if let Some(tree) = real_compiler(root, ocaml_bin)?
        .parent()
        .and_then(Path::parent)
    {
        set(&mut env, "OCAMLLIB", &tree.join("lib/ocaml"));
    }
    set(&mut env, "HOME", &home);
    set(&mut env, "XDG_CACHE_HOME", &home.join(".cache"));
    set(&mut env, "XDG_CONFIG_HOME", &home.join(".config"));
    set(&mut env, "XDG_DATA_HOME", &home.join(".local"));
    set(&mut env, "TMPDIR", &tmp);
    let lib_dir = root.join(ocaml_bin).join("../lib");
    let lib = fs::canonicalize(&lib_dir).map_or(lib_dir, |path| without_verbatim(&path));
    if cfg!(windows) {
        let shell = msvc::command_interpreter()?;
        msvc_env(
            &mut env,
            &prefixes,
            &tmp,
            &shell,
            &static_zstd(scratch, &lib)?,
        );
        return Ok(env);
    }
    let mut static_dir = None;
    let zstd = lib.join("libzstd.a");
    if zstd.is_file() {
        let dir = scratch.join("static");
        fs::create_dir_all(&dir).map_err(|error| io("static", &error))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&zstd, dir.join("libzstd.a"))
            .map_err(|error| io("libzstd.a", &error))?;
        static_dir = Some(dir);
    }
    if cfg!(target_os = "macos") {
        for key in ["CONDA_OCAML_MKDLL", "CONDA_OCAML_MKEXE"] {
            if let Some(linker) = env.get_mut(key) {
                linker.push_str(" -Wl,-S");
            }
        }
    } else {
        let search = match env.get("LD_LIBRARY_PATH") {
            Some(old) if !old.is_empty() => format!("{}:{old}", lib.display()),
            _ => lib.display().to_string(),
        };
        let _unused7 = env.insert("LD_LIBRARY_PATH".to_owned(), search);
    }
    let mkexe = env.get("CONDA_OCAML_MKEXE").cloned().unwrap_or_default();
    let _unused4 = env.insert(
        "CONDA_OCAML_MKEXE".to_owned(),
        mkexe_command(&mkexe, &lib, static_dir.as_deref()),
    );
    Ok(env)
}

pub(crate) fn fix_library_default(workspace: &Path) -> Result<(), String> {
    let path = workspace.join(WORKSPACE);
    fs::File::create_new(&path)
        .and_then(|mut file| {
            write!(
                file,
                "(lang dune 3.0)\n(env\n (_\n  (link_flags\n   (:standard {}))))\n",
                FIXED_LIBRARY_DEFAULT.join(" ")
            )
        })
        .map_err(|error| io(&path.display().to_string(), &error))
}

pub(crate) fn build_library(
    root: &Path,
    dir: &Path,
    env: &BTreeMap<String, String>,
    jobs: &str,
    dune: &str,
    package: &str,
) -> Result<(), String> {
    let dune_file = dir.join("dune");
    let failed = |verb: &str, reason: &str| {
        format!("ocaml_dune_library {package}: cannot {verb} the package's dune file: {reason}")
    };
    let vendored = if dir.join(package).join(PROJECT).exists() {
        read_file_if_exists(&dune_file)
            .map_err(|error| failed("read", &read_reason(&dune_file, &error)))?
            .and_then(|text| without_vendored_dirs(&String::from_utf8_lossy(&text)))
    } else {
        None
    };
    let install = format!("@{package}/install");
    let args: Vec<&str> = if let Some(text) = vendored {
        dx_atomic_fs::write_scratch(&dune_file, text.as_bytes())
            .map_err(|error| failed("write", &error.to_string()))?;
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

pub(crate) fn add_standard_packages(
    env: &mut BTreeMap<String, String>,
    dir: &Path,
) -> Result<(), String> {
    for package in STANDARD_PACKAGES {
        let meta = dir.join(package).join("META");
        fs::create_dir_all(dir.join(package))
            .map_err(|error| io(&meta.display().to_string(), &error))?;
        dx_atomic_fs::write_scratch(&meta, STANDARD_META).map_err(|error| error.to_string())?;
    }
    let listed = env.get("OCAMLPATH").cloned().unwrap_or_default();
    let dirs = env::split_paths(&listed)
        .filter(|path| !path.as_os_str().is_empty())
        .chain([dir.to_path_buf()]);
    let path = env::join_paths(dirs).map_err(|error| error.to_string())?;
    let _old = env.insert("OCAMLPATH".to_owned(), path.to_string_lossy().into_owned());
    Ok(())
}

pub(crate) fn add_shell(
    env: &mut BTreeMap<String, String>,
    dir: &Path,
    shell: &Path,
) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|error| io(&dir.display().to_string(), &error))?;
    for name in ["bash", "sh"] {
        link_file(shell, &dir.join(name)).map_err(|error| io(name, &error))?;
    }
    let old = env.get("PATH").cloned().unwrap_or_default();
    let path = env::join_paths(env::split_paths(&old).chain([dir.to_path_buf()]))
        .map_err(|error| error.to_string())?;
    let _old = env.insert("PATH".to_owned(), path.to_string_lossy().into_owned());
    Ok(())
}

pub(crate) fn add_package_tools(env: &mut BTreeMap<String, String>) -> Result<(), String> {
    let Some(packages) = env.get("OCAMLPATH") else {
        return Ok(());
    };
    let mut found = Vec::new();
    for dir in env::split_paths(packages) {
        for entry in fs::read_dir(&dir).map_err(|error| io(&dir.display().to_string(), &error))? {
            let tools = entry
                .map_err(|error| io(&dir.display().to_string(), &error))?
                .path()
                .join(TOOLS);
            if tools.is_dir() {
                found.push(tools);
            }
        }
    }
    found.sort();
    let old = env.get("PATH").cloned().unwrap_or_default();
    found.extend(env::split_paths(&old));
    let path = env::join_paths(found).map_err(|error| error.to_string())?;
    let _old = env.insert("PATH".to_owned(), path.to_string_lossy().into_owned());
    Ok(())
}

pub(crate) fn unlisted_stubs(
    lib: &Path,
    archives: &[(String, String)],
    stubs: &[(String, String)],
) -> Option<String> {
    archives
        .iter()
        .filter_map(|(archive, _)| {
            let path = Path::new(archive);
            let name = path.file_stem()?.to_str()?;
            let folder = path.parent()?;
            Some(["a", "lib"].map(|extension| {
                folder
                    .join(format!("lib{name}_stubs.{extension}"))
                    .to_string_lossy()
                    .replace('\\', "/")
            }))
        })
        .flatten()
        .find(|name| lib.join(name).is_file() && stubs.iter().all(|(listed, _)| listed != name))
}

pub(crate) struct Installed<'request> {
    pub(crate) archives: &'request [(String, String)],
    pub(crate) optional: &'request [String],
    pub(crate) package: &'request str,
    pub(crate) shared: &'request [(String, String)],
    pub(crate) stubs: &'request [(String, String)],
    pub(crate) tree: &'request str,
}

pub(crate) fn install_library(
    root: &Path,
    install: &Path,
    installed: &Installed<'_>,
    empty_archive: &dyn Fn(&str, &Path) -> Result<(), String>,
) -> Result<(), String> {
    let &Installed {
        archives,
        optional,
        package,
        shared,
        stubs,
        tree,
    } = installed;
    let lib = install.join("lib").join(package);
    if let Some(name) = unlisted_stubs(&lib, archives, stubs) {
        return Err(format!(
            "ocaml_dune_library {package}: the package has the C stubs {name}; add them to stubs"
        ));
    }
    if !archives.is_empty() && archives.iter().all(|(name, _)| !lib.join(name).is_file()) {
        let names: Vec<&str> = archives.iter().map(|(name, _)| name.as_str()).collect();
        return Err(format!(
            "ocaml_dune_library {package}: dune built none of {}; set libraries to the dune names of the package's libraries",
            names.join(", ")
        ));
    }
    let output = root.join(tree);
    if lib.is_dir() {
        copy_tree(&lib, &output)?;
    }
    let tools = install.join("bin");
    if tools.is_dir() {
        copy_tree(&tools, &output.join(TOOLS))?;
    }
    let shared_lib = install.join("lib/stublibs");
    let files = archives
        .iter()
        .chain(stubs)
        .map(|file| (&lib, file))
        .chain(shared.iter().map(|file| (&shared_lib, file)));
    let mut missing = Vec::new();
    for (from, (name, to)) in files {
        let built = from.join(name);
        let target = root.join(to);
        if built.is_file() {
            copy_tree(&built, &target)?;
        } else if optional.contains(name) || is_beside_a_cmxa(&built) {
            empty_archive(name, &target)?;
        } else {
            missing.push(name.as_str());
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "ocaml_dune_library {package}: dune built no {}; correct the names in libraries and stubs, or list what dune may skip in optional_libraries",
            missing.join(", ")
        ));
    }
    Ok(())
}

pub(crate) fn typed_trees(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let failed = |error: Error| io(&dir.display().to_string(), &error);
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        if path.is_dir() {
            found.extend(typed_trees(&path)?);
        } else if matches!(
            path.extension().and_then(OsStr::to_str),
            Some("cmt" | "cmti")
        ) {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

fn remap_typed_trees(
    ocaml_bin: &Path,
    scratch: &Path,
    env: &BTreeMap<String, String>,
    tree: &Path,
) -> Result<(), String> {
    let found = typed_trees(tree)?;
    if found.is_empty() {
        return Ok(());
    }
    let script = scratch.join("remap_cmt.ml");
    let list = scratch.join("typed_trees");
    let mut lines = String::new();
    for path in &found {
        let _written = writeln!(lines, "{}", path.display());
    }
    for (path, text) in [(&script, REMAP_CMT), (&list, lines.as_str())] {
        dx_atomic_fs::write_scratch(path, text.as_bytes()).map_err(|error| error.to_string())?;
    }
    let script = script.to_string_lossy();
    let list = list.to_string_lossy();
    run(
        &ocaml_bin.join(executable("ocaml")),
        &["-I", "+compiler-libs", "ocamlcommon.cma", &script, &list],
        scratch,
        env,
    )
}

fn is_beside_a_cmxa(built: &Path) -> bool {
    matches!(built.extension().and_then(OsStr::to_str), Some("a" | "lib"))
        && built.with_extension("cmxa").is_file()
}

fn write_empty_archive(
    compilers: &Path,
    dir: &Path,
    env: &BTreeMap<String, String>,
    name: &str,
    output: &Path,
) -> Result<(), String> {
    let compiler = match Path::new(name).extension().and_then(OsStr::to_str) {
        Some("cmxa") => "ocamlopt.opt",
        Some("cma") => "ocamlc.opt",
        _ => {
            return dx_atomic_fs::write_scratch(output, EMPTY_ARCHIVE)
                .map_err(|error| error.to_string());
        }
    };
    let target = output.to_string_lossy();
    run(
        &compilers.join(executable(compiler)),
        &["-a", "-o", &target],
        dir,
        env,
    )
}

pub(crate) fn execute(request: &Request) -> Result<(), String> {
    let root = env::current_dir().map_err(|error| io("current directory", &error))?;
    let scratch = scratch_in(&env::temp_dir())?;
    let ocaml_bin = root.join(&request.ocaml_bin);
    let mut env = step_env(&root, scratch.path(), Path::new(&request.ocaml_bin))?;
    let jobs = request.jobs.as_str();
    match &request.step {
        Step::Bootstrap { source, output } => {
            let dir = scratch.path().join("dune");
            copy_tree(&root.join(source), &dir)?;
            run(
                &ocaml_bin.join(executable("ocaml")),
                &["boot/bootstrap.ml", "-j", jobs],
                &dir,
                &env,
            )?;
            copy_tree(&dir.join("_boot/dune.exe"), &root.join(output))
        }
        Step::Build {
            workspace,
            dune,
            target,
            output,
        } => {
            let dir = scratch.path().join("ws");
            copy_tree(&root.join(workspace), &dir)?;
            fix_library_default(&dir)?;
            add_standard_packages(&mut env, &scratch.path().join("standard"))?;
            let goal = format!("./{target}");
            run(
                &root.join(dune),
                &["build", "--release", "--display=quiet", "-j", jobs, &goal],
                &dir,
                &env,
            )?;
            copy_tree(&dir.join("_build/default").join(target), &root.join(output))
        }
        Step::Library {
            archives,
            dune,
            optional,
            package,
            shared,
            shell,
            stubs,
            tree,
            workspace,
        } => {
            let dir = scratch.path().join("ws");
            copy_tree(&root.join(workspace), &dir)?;
            if !dir.join(WORKSPACE).exists() {
                fix_library_default(&dir)?;
            }
            add_package_tools(&mut env)?;
            add_standard_packages(&mut env, &scratch.path().join("standard"))?;
            if let Some(shell) = shell {
                add_shell(&mut env, &scratch.path().join("shell"), &root.join(shell))?;
            }
            build_library(&root, &dir, &env, jobs, dune, package)?;
            install_library(
                &root,
                &dir.join("_build/install/default"),
                &Installed {
                    archives,
                    optional,
                    package,
                    shared,
                    stubs,
                    tree,
                },
                &|name, output| write_empty_archive(&ocaml_bin, scratch.path(), &env, name, output),
            )?;
            remap_typed_trees(&ocaml_bin, scratch.path(), &env, &root.join(tree))
        }
    }
}

pub(crate) fn run_from_args(args: &[String]) -> Result<i32, String> {
    execute(&parse(args)?)?;
    Ok(0)
}
