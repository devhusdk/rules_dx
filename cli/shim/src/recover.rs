use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_digest::sha256_hex;
use dx_error::code::ErrorCode;
use dx_error::stdio;
use dx_module_bazel::{ModuleFile, USER_PATCHES_LABEL, Value};
use dx_process_core::capture;

use crate::head::{self, SERVER_IDLE, TOOL_TIMEOUT, io_failure};
use crate::protocol::LaunchError;
use crate::run::command;
use crate::spec::Spec;

const WRITERS: [&str; 3] = ["generate", "init", "upgrade"];
const LOCATION_FILE: &str = "/BUILD.bazel:";

pub(crate) fn writes_generated(args: &[OsString]) -> bool {
    command(args).is_some_and(|name| WRITERS.iter().any(|writer| name == writer))
        && args
            .iter()
            .take_while(|arg| *arg != "--")
            .any(|arg| arg == "--apply")
}

pub(crate) fn includes_generated(workspace: &Path) -> Result<bool, LaunchError> {
    let path = workspace.join("MODULE.bazel");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(io_failure("read", &path, &error)),
    };
    let module = ModuleFile::parse(&text).map_err(|error| {
        LaunchError::of(
            ErrorCode::InvalidConfig,
            format!("cannot parse {}: {error}", path.display()),
        )
    })?;
    Ok(module.calls_named("include").any(|call| {
        matches!(
            call.positional.first().or_else(|| call.arg("label")),
            Some(Value::Str(label)) if label.value == USER_PATCHES_LABEL
        )
    }))
}

pub(crate) fn dx(
    workspace: &Path,
    startup: &[String],
    label: &str,
    cache: &Path,
) -> Result<Option<PathBuf>, LaunchError> {
    let mut preflight = startup.to_vec();
    preflight.extend(["build", "--check_direct_dependencies=off", label].map(str::to_owned));
    let Err(failed) = head::build(workspace, &preflight, "cannot build dx") else {
        return Ok(None);
    };
    let Some(source) = source_of(workspace, startup, label) else {
        return Err(failed);
    };
    stdio::eprint_line(format_args!(
        "dx: {label} does not build with this workspace's generated files; building dx from {} to refresh them",
        source.display()
    ));
    build(&source, cache).map(Some)
}

fn source_of(workspace: &Path, startup: &[String], label: &str) -> Option<PathBuf> {
    let mut query = Command::new("bazel");
    let _args = query
        .args(startup)
        .args(["query", "--output=location", label])
        .current_dir(workspace);
    let found = capture::run_checked(&mut query, TOOL_TIMEOUT).ok()?;
    let text = found.stdout_text();
    let root = root_of(&text)?;
    let real = fs::canonicalize(root).ok()?;
    Some(dx_path::without_verbatim(&real))
}

fn root_of(location: &str) -> Option<&Path> {
    let (package, _) = location.lines().next()?.rsplit_once(LOCATION_FILE)?;
    Path::new(package).ancestors().nth(2)
}

fn build(source: &Path, cache: &Path) -> Result<PathBuf, LaunchError> {
    let spec = Spec::read(source)?;
    let key = sha256_hex(source.as_os_str().as_encoded_bytes());
    let mut output_base = OsString::from("--output_base=");
    output_base.push(cache.join("recover").join(key.get(..16).unwrap_or(&key)));
    let startup = [
        SERVER_IDLE.to_owned(),
        output_base.to_string_lossy().into_owned(),
    ];
    let mut flags = spec.first_flags(source, &startup);
    flags
        .options
        .extend(["--lockfile_mode=off", "--symlink_prefix=/"].map(str::to_owned));
    let context = "cannot build dx from the rules_dx source";
    head::build(source, &spec.build_args(&flags), context)?;
    let mut info = Command::new("bazel");
    let _args = info
        .args(&flags.startup)
        .arg("info")
        .args(&flags.options)
        .arg("bazel-bin")
        .current_dir(source);
    let found = capture::run_checked(&mut info, TOOL_TIMEOUT).map_err(|error| {
        LaunchError::of(
            ErrorCode::BazelFailed,
            format!("cannot read bazel-bin in {}: {error}", source.display()),
        )
    })?;
    built(&spec, Path::new(found.stdout_text().trim()))
}

fn built(spec: &Spec, bazel_bin: &Path) -> Result<PathBuf, LaunchError> {
    let relative = spec.binary(Path::new(""));
    let inside = relative.strip_prefix("bazel-bin").map_err(|error| {
        LaunchError::of(
            ErrorCode::InvalidConfig,
            format!("{} is not under bazel-bin: {error}", relative.display()),
        )
    })?;
    Ok(bazel_bin.join(inside))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn only_a_command_that_applies_generated_files_is_recovered() {
        for (words, writes) in [
            (&["generate", "--apply"][..], true),
            (&["--apply", "init"], true),
            (&["upgrade", "--to", "1.2.3", "--apply"], true),
            (&["generate"], false),
            (&["generate", "--", "--apply"], false),
            (&["build", "--apply"], false),
            (&[], false),
        ] {
            assert_eq!(writes_generated(&args(words)), writes, "{words:?}");
        }
    }

    #[test]
    fn a_workspace_includes_generated_files_by_an_include_call() {
        let scratch = dx_test_scratch::tempdir("dx-shim-recover-");
        assert!(!includes_generated(scratch.path()).expect("no module"));
        let module = scratch.path().join("MODULE.bazel");
        for (text, included) in [
            ("module(name = \"app\")\n".to_owned(), false),
            (format!("include(\"{USER_PATCHES_LABEL}\")\n"), true),
            (
                format!("include(\n    \"{USER_PATCHES_LABEL}\",\n    dev_dependency = True,\n)\n"),
                true,
            ),
            (format!("print(\"{USER_PATCHES_LABEL}\")\n"), false),
        ] {
            fs::write(&module, &text).expect("module");
            assert_eq!(
                includes_generated(scratch.path()).expect("read"),
                included,
                "{text}"
            );
        }
        fs::remove_file(&module).expect("rm");
        fs::create_dir_all(&module).expect("dir");
        let unreadable = includes_generated(scratch.path()).expect_err("a directory");
        assert!(
            unreadable.message.starts_with("cannot read"),
            "{unreadable}"
        );
    }

    #[test]
    fn the_source_root_is_two_packages_above_the_launcher() {
        let line = "C:/out/external/rules_dx+/dx/launch/BUILD.bazel:10:6: alias rule @@rules_dx+//dx/launch:dx\n";
        assert_eq!(root_of(line), Some(Path::new("C:/out/external/rules_dx+")));
        assert_eq!(root_of("ERROR: nothing"), None);
        assert_eq!(root_of(""), None);
    }
}
