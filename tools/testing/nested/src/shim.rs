use crate::layout::output_base_flag;
use crate::reaper::{REAP_ENV, reap};
use crate::shared;
#[cfg(windows)]
use core::iter;
use dx_path::host::Os;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process;
#[cfg(unix)]
use std::process::Command;

#[inline]
pub fn shim_args(argv: &[String]) -> Result<String, String> {
    let mut text = String::new();
    for arg in argv {
        if arg.contains(['\n', '\r']) {
            return Err(format!(
                "nested Bazel startup argument has a line break: {arg:?}"
            ));
        }
        text.push_str(arg);
        text.push('\n');
    }
    Ok(text)
}

#[must_use]
#[inline]
pub fn shim_argv(text: &str, forwarded: &[OsString]) -> Option<(OsString, Vec<OsString>)> {
    let mut lines = text
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line));
    let program = OsString::from(lines.next().filter(|line| !line.is_empty())?);
    let mut args: Vec<OsString> = lines
        .filter(|line| !line.is_empty())
        .map(OsString::from)
        .collect();
    args.extend(forwarded.iter().cloned());
    Some((program, args))
}

#[inline]
pub fn shim_main() -> i32 {
    if let Some(owner) = env::var_os(REAP_ENV) {
        let workspaces = env::args_os().nth(1).map(PathBuf::from);
        return workspaces.map_or(2, |dir| reap(&owner.to_string_lossy(), &dir));
    }
    let Ok(me) = env::current_exe().inspect_err(|error| {
        shared::warn(&format!("nested bazel shim: cannot find itself: {error}"));
    }) else {
        return 2;
    };
    let sidecar = me.with_extension("args");
    let Ok(text) = fs::read_to_string(&sidecar).inspect_err(|error| {
        shared::warn(&format!(
            "nested bazel shim: cannot read {}: {error}",
            sidecar.display()
        ));
    }) else {
        return 2;
    };
    let forwarded: Vec<OsString> = own_output_base(&me)
        .map(OsString::from)
        .into_iter()
        .chain(env::args_os().skip(1))
        .collect();
    let Some((program, args)) = shim_argv(&text, &forwarded) else {
        shared::warn(&format!(
            "nested bazel shim: {} names no Bazel",
            sidecar.display()
        ));
        return 2;
    };
    run_launcher(&program, &args)
}

fn own_output_base(wrapper: &Path) -> Option<String> {
    let home = wrapper.parent()?.parent()?;
    output_base_flag(Os::host(), home, &env::current_dir().ok()?)
}

#[cfg(unix)]
fn run_launcher(program: &std::ffi::OsStr, args: &[OsString]) -> i32 {
    use std::os::unix::process::CommandExt as _;
    let error = Command::new(program).args(args).exec();
    shared::warn(&format!(
        "nested bazel shim: cannot run {}: {error}",
        program.to_string_lossy()
    ));
    127
}

#[cfg(not(unix))]
fn run_launcher(program: &std::ffi::OsStr, args: &[OsString]) -> i32 {
    use dx_process_core::lifecycle::{self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec};
    let cwd = env::current_dir().unwrap_or_default();
    let command_line = iter::once(program.to_owned())
        .chain(args.iter().cloned())
        .collect();
    let spec = StreamSpec::new(
        command_line,
        cwd,
        EnvPolicy::Inherited { extra: Vec::new() },
        lifecycle::stream_group(),
    );
    match lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None) {
        Ok(StreamOutcome::Exited(exit)) => exit.code().unwrap_or(1),
        Ok(_) => 1,
        Err(error) => {
            shared::warn(&format!(
                "nested bazel shim: cannot run {}: {error}",
                program.to_string_lossy()
            ));
            127
        }
    }
}

#[inline]
pub fn install_shim(src: &Path, dst: &Path) -> Result<(), String> {
    let wanted =
        fs::read(src).map_err(|error| format!("cannot read {}: {error}", src.display()))?;
    if fs::read(dst).is_ok_and(|have| have == wanted) {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        clean_old_shims(parent, dst);
    }
    if fs::symlink_metadata(dst).is_ok() {
        dx_os_sys::fs::make_writable(dst);
        if fs::remove_file(dst).is_err() {
            let aside = old_shim(dst, process::id());
            fs::rename(dst, &aside)
                .map_err(|error| format!("cannot move {} aside: {error}", dst.display()))?;
        }
    }
    copy_outside_this_process(src, dst)?;
    dx_os_sys::fs::make_writable(dst);
    dx_os_sys::fs::set_executable(dst)
        .map_err(|error| format!("cannot chmod {}: {error}", dst.display()))
}

#[cfg(unix)]
fn copy_outside_this_process(src: &Path, dst: &Path) -> Result<(), String> {
    let run = dx_testing::CommandExt::run_output(Command::new("/bin/cp").arg(src).arg(dst))
        .map_err(|error| format!("cannot run cp for {}: {error}", dst.display()))?;
    if run.status.success() {
        return Ok(());
    }
    Err(format!(
        "cannot copy {} to {}: {}: {}",
        src.display(),
        dst.display(),
        run.status,
        String::from_utf8_lossy(&run.stderr).trim()
    ))
}

#[cfg(not(unix))]
fn copy_outside_this_process(src: &Path, dst: &Path) -> Result<(), String> {
    fs::copy(src, dst)
        .map(drop)
        .map_err(|error| format!("cannot write {}: {error}", dst.display()))
}

pub(crate) fn old_shim(dst: &Path, pid: u32) -> PathBuf {
    let mut name = dst.file_name().unwrap_or_default().to_owned();
    name.push(format!(".old-{pid}"));
    dst.with_file_name(name)
}

fn clean_old_shims(dir: &Path, dst: &Path) {
    let Some(name) = dst
        .file_name()
        .map(|name| format!("{}.old-", name.to_string_lossy()))
    else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if entry.file_name().to_string_lossy().starts_with(&name) {
            dx_os_sys::fs::make_writable(&entry.path());
            dx_atomic_fs::discard_file(entry.path());
        }
    }
}
