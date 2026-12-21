use crate::constants::LEAKS_PACKAGE;
use crate::manifest::Manifest;
use crate::probes::{capture, leaks_build_host};
use dx_nested::compose::{compose_module, write_user_patches};
use dx_path::host::Os;
use std::env;
use std::fs;
use std::fs::File;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

pub(crate) fn git(source: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(dx_test_git::git_program());
    let _unused25 = command.arg("-C").arg(source).args(args);
    let outcome = capture(command)?;
    if outcome.exit != 0i32 {
        return Err(format!(
            "git {args:?} failed: {}",
            outcome.stderr.trim_end()
        ));
    }
    Ok(outcome.stdout.trim().to_owned())
}

fn native(path: &Path) -> bool {
    use std::io::Read as _;
    let mut head = [0u8; 20];
    if File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_err()
    {
        return false;
    }
    let mach_o = [
        b"\xcf\xfa\xed\xfe".as_slice(),
        b"\xfe\xed\xfa\xcf",
        b"\xca\xfe\xba\xbe",
    ]
    .iter()
    .any(|magic| head.starts_with(magic));
    mach_o
        || head.starts_with(b"MZ")
        || (head.starts_with(b"\x7fELF") && dx_binfmt::machine(&head).is_some())
}

pub(crate) fn read_head(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let mut head = Vec::new();
    let _unused42 = File::open(path)
        .and_then(|file| file.take(4096).read_to_end(&mut head))
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    Ok(head)
}

#[must_use]
#[inline]
pub fn relocatable(head: &[u8]) -> bool {
    if !head.starts_with(b"MZ") {
        return true;
    }
    let Some(pe) = head
        .get(0x3c..0x40)
        .and_then(|item| <[u8; 4]>::try_from(item).ok())
        .map(|item| u32::from_le_bytes(item) as usize)
    else {
        return true;
    };
    if head.get(pe..pe + 4) != Some(b"PE\0\0".as_slice()) {
        return true;
    }
    head.get(pe + 22)
        .is_none_or(|characteristics| characteristics & 0x1 == 0)
}

#[inline]
pub fn bazel_real(stdout: &str) -> Result<PathBuf, String> {
    let lookup = |key: &str| {
        stdout.lines().find_map(|line| {
            let (name, found) = line.trim_end().split_once('=')?;
            Some(found)
                .filter(|found| name.eq_ignore_ascii_case(key) && !found.is_empty())
                .map(str::to_owned)
        })
    };
    if let Some(real) = lookup("BAZEL_REAL") {
        return Ok(PathBuf::from(real));
    }
    lookup("PATH")
        .and_then(|path| path.split(';').next().map(str::to_owned))
        .filter(|dir| !dir.is_empty())
        .map(|dir| Path::new(&dir).join(dx_path::host::host_filename("bazel")))
        .ok_or_else(|| "bazelisk --print_env printed neither BAZEL_REAL nor PATH".to_owned())
}

pub(crate) fn find_bazelisk(os: Os, chosen: Option<&str>, path: &str) -> Result<PathBuf, String> {
    if let Some(chosen) = chosen.filter(|chosen| !chosen.is_empty()) {
        let mut chosen = PathBuf::from(chosen);
        let suffix = os.exe_suffix();
        let exe = PathBuf::from(format!("{}{suffix}", chosen.display()));
        if !suffix.is_empty() && chosen.extension().is_none() && exe.is_file() {
            chosen = exe;
        }
        if !native(&chosen) {
            return Err(format!(
                "DX_HERMETIC_BAZELISK {} is not a native bazelisk binary; a wrapper script would run outside the isolation",
                chosen.display()
            ));
        }
        return Ok(chosen);
    }
    for name in ["bazelisk", "bazel"] {
        for dir in env::split_paths(path).filter(|dir| !dir.as_os_str().is_empty()) {
            let candidate = dir.join(dx_path::host::host_filename(name));
            if candidate.is_file() && native(&candidate) {
                return Ok(candidate);
            }
        }
    }
    Err("no native bazelisk: set DX_HERMETIC_BAZELISK or put bazelisk on PATH".to_owned())
}

pub(crate) fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    fs::write(path, text).map_err(|err| format!("cannot write {}: {err}", path.display()))
}

pub(crate) fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|err| format!("cannot copy {} to {}: {err}", from.display(), to.display()))
}

#[must_use]
#[inline]
pub fn consumer_build(text: &str, repo_name: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut depth = 0i32;
    for line in text.lines() {
        let drop = if depth > 0i32 {
            true
        } else {
            (line.starts_with("package(") && line != "package(default_visibility = _PUBLIC)")
                || line.starts_with("exports_files(")
                || line.starts_with("real_source_target(")
                || (line.starts_with("load(") && line.contains("//core/quality:fixtures.bzl"))
        };
        if drop {
            depth += i32::try_from(line.matches('(').count()).unwrap_or(i32::MAX)
                - i32::try_from(line.matches(')').count()).unwrap_or(i32::MAX);
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("visibility = ") && trimmed.ends_with("],") {
            continue;
        }
        out.push(line.replace("@rules_dx//", &format!("@{repo_name}//")));
    }
    let mut joined = String::new();
    for line in out {
        if line.is_empty() && (joined.is_empty() || joined.ends_with("\n\n")) {
            continue;
        }
        joined.push_str(&line);
        joined.push('\n');
    }
    format!("{}\n", joined.trim_end())
}

pub(crate) fn executable(path: &Path) -> Result<(), String> {
    dx_os_sys_core::fs::set_executable(path)
        .map_err(|err| format!("cannot mark {} executable: {err}", path.display()))
}

pub(crate) fn accepted_licenses(fragment: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for line in fragment.lines() {
        let Some(rest) = line.trim().strip_prefix("dx_licenses.accept(") else {
            continue;
        };
        let body = rest.split(']').next().unwrap_or_default();
        let list = body.split('[').nth(1).unwrap_or_default();
        ids.extend(
            list.split(',')
                .map(|id| id.trim().trim_matches('"'))
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
        );
    }
    ids
}

pub(crate) fn without_license_tags(fragment: &str) -> String {
    fragment
        .lines()
        .filter(|line| {
            let line = line.trim();
            !line.starts_with("dx_licenses.accept(") && !line.starts_with("dx_licenses = ")
        })
        .fold(String::new(), |mut text, line| {
            text.push_str(line);
            text.push('\n');
            text
        })
}

fn run_init(manifest: &Manifest, workspace: &Path) -> Result<(), String> {
    let workspace_text = workspace.to_string_lossy().into_owned();
    let mut args = vec![
        "init".to_owned(),
        "--apply".to_owned(),
        "--no-generate".to_owned(),
        "--workspace".to_owned(),
        workspace_text,
    ];
    if let Some(path) = manifest.module_fragment.as_ref() {
        let fragment = fs::read_to_string(path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        for id in accepted_licenses(&fragment) {
            args.push("--accept-license".to_owned());
            args.push(id);
        }
    }
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let init = dx_testing::run(&manifest.dx, &arg_refs, &[])
        .map_err(|err| format!("cannot run dx init: {err}"))?;
    if !init.status.success() {
        let output = init.combined();
        return Err(match output.trim_end() {
            "" => format!("dx init failed ({})", init.status),
            detail => format!("dx init failed ({}): {detail}", init.status),
        });
    }
    Ok(())
}

fn materialize_init(manifest: &Manifest, workspace: &Path, source: &Path) -> Result<(), String> {
    run_init(manifest, workspace)?;
    let snippet = fs::read_to_string(workspace.join("MODULE.bazel"))
        .map_err(|err| format!("dx init wrote no MODULE.bazel: {err}"))?;
    let raw_fragment = match &manifest.module_fragment {
        Some(path) => fs::read_to_string(path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?,
        None => String::new(),
    };
    let fragment = without_license_tags(&raw_fragment);
    let composed = compose_module(
        &snippet,
        &manifest.module,
        &manifest.repo_name,
        &fragment,
        source,
    )?;
    let module = match env::var(dx_floor::OVERRIDES_ENV) {
        Ok(spec) if !spec.trim().is_empty() => {
            dx_floor::apply_overrides(&composed, &dx_floor::parse_pairs(&spec)?)?
        }
        _ => composed,
    };
    write(&workspace.join("MODULE.bazel"), &module)?;
    let _unused26 = write_user_patches(workspace)?;
    copy(&manifest.bazelversion, &workspace.join(".bazelversion"))
}

#[inline]
pub fn rename_preset(workspace: &Path, repo_name: &str) -> Result<(), String> {
    let path = workspace.join(dx_preset::PRESET_FILE);
    let text = fs::read_to_string(&path)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    write(
        &path,
        &text.replace("@rules_dx//", &format!("@{repo_name}//")),
    )
}

#[inline]
pub fn materialize(
    manifest: &Manifest,
    workspace: &Path,
    source: &Path,
    ambient: &str,
) -> Result<(), String> {
    fs::create_dir_all(workspace)
        .map_err(|err| format!("cannot create {}: {err}", workspace.display()))?;
    let repo = &manifest.repo_name;
    materialize_init(manifest, workspace, source)?;
    for entry in &manifest.files {
        let (src, dest) = (&entry.0, &entry.1);
        if dest.ends_with("BUILD.bazel") {
            let text = fs::read_to_string(src)
                .map_err(|err| format!("cannot read {}: {err}", src.display()))?;
            write(&workspace.join(dest), &consumer_build(&text, repo))?;
        } else {
            copy(src, &workspace.join(dest))?;
        }
    }
    let module_path = workspace.join("MODULE.bazel");
    let module = fs::read_to_string(&module_path)
        .map_err(|err| format!("cannot read {}: {err}", module_path.display()))?;
    run_init(manifest, workspace)?;
    write(&module_path, &module)?;
    rename_preset(workspace, repo)?;
    write(
        &workspace.join(LEAKS_PACKAGE).join("BUILD.bazel"),
        &leaks_build_host(Os::host(), ambient),
    )
}
