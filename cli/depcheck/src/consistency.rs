use crate::ecosystem::{
    ansible, beam, cc, dart, dlang, dotnet, fortran, go, haskell, js, julia, jvm, lua,
    manifest_text, ocaml, perl, php, powershell, python, ruby, rust, swift, zig,
};
use crate::version::satisfies_for;
use crate::{DepInfo, DepcheckError, LockVersions, WorkspaceLocks};
use alloc::collections::BTreeMap;
use core::fmt::Write;
use dx_ecosystems::Language;
use dx_error::stdio::counted;
use dx_error::{DxError, Location};
use std::path::Path;

type DepLoader = fn(Language, &Path) -> Result<BTreeMap<String, DepInfo>, DepcheckError>;

type PkgLoader = fn(Language, &Path) -> Result<LockVersions, DepcheckError>;

#[derive(Clone, Copy)]
pub(crate) struct Pair<'a> {
    eco: Language,
    load_deps: DepLoader,
    load_pkgs: PkgLoader,
    lock: &'a Path,
    manifest: &'a Path,
}

fn check_maps(
    eco: Language,
    deps: &BTreeMap<String, DepInfo>,
    pkgs: &LockVersions,
    cc_lock_sha: &BTreeMap<String, String>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), DxError> {
    let mut failures = Vec::new();
    for (name, info) in deps {
        let key = if info.package.is_empty() {
            name
        } else {
            &info.package
        };
        let alt = if key.contains('_') {
            key.replace('_', "-")
        } else {
            key.replace('-', "_")
        };
        let found = pkgs
            .get(key)
            .filter(|value| !value.is_empty())
            .or_else(|| pkgs.get(&alt).filter(|value| !value.is_empty()));
        let Some(locked) = found else {
            failures.push(format!(
                "missing lock entry for '{}' (manifest requires {})",
                info.raw, info.spec
            ));
            continue;
        };
        if !locked
            .iter()
            .any(|value| satisfies_for(eco, &info.spec, value))
        {
            failures.push(format!(
                "stale lock entry for '{}': manifest requires {}, lock has {}",
                info.raw,
                info.spec,
                locked.join(", ")
            ));
        } else if eco == Language::Zig {
            let want = info.sha256.trim();
            if want.is_empty() {
                failures.push(format!("missing hash for '{}'", info.raw));
            } else if !locked.iter().any(|value| value.trim() == want) {
                failures.push(format!(
                    "stale hash for '{}': manifest has {want}, lock has {}",
                    info.raw,
                    locked.join(", ")
                ));
            }
        } else if eco == Language::Cc {
            let want_sha = info.sha256.trim().to_owned();
            let got_sha = cc_lock_sha
                .get(name)
                .cloned()
                .unwrap_or_default()
                .trim()
                .to_owned();
            if want_sha.is_empty() {
                failures.push(format!(
                    "missing sha256 for '{}' (every http_archive carries sha256/integrity)",
                    info.raw
                ));
            } else if want_sha != got_sha {
                failures.push(format!(
                    "stale sha256 for '{}': manifest has {want_sha}, lock has {got_sha}",
                    info.raw
                ));
            }
        }
    }
    report(eco, deps.len(), &failures, stdout, stderr)
}

pub(crate) fn check_pair(
    pair: Pair<'_>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), DxError> {
    if !pair.manifest.exists() {
        return Err(reported(
            stderr,
            DxError::usage(format!("manifest missing: {}", pair.manifest.display())),
        ));
    }
    if !pair.lock.exists() {
        return Err(reported(
            stderr,
            DxError::usage(format!(
                "lock missing: {} (declare lock inputs, do not skip)",
                pair.lock.display()
            )),
        ));
    }
    let deps = match (pair.load_deps)(pair.eco, pair.manifest) {
        Ok(deps) => deps,
        Err(err) => {
            return Err(reported(stderr, err.into()));
        }
    };
    if matches!(pair.eco, Language::Js | Language::Ts) {
        return match check_pnpm(&deps, pair.manifest, pair.lock) {
            Ok(failures) => report(pair.eco, deps.len(), &failures, stdout, stderr),
            Err(err) => Err(reported(stderr, located(err, pair.lock))),
        };
    }
    let pkgs = match (pair.load_pkgs)(pair.eco, pair.lock) {
        Ok(pkgs) => pkgs,
        Err(err) => {
            return Err(reported(stderr, located(err, pair.lock)));
        }
    };
    let cc_lock_sha = if pair.eco == Language::Cc {
        cc::parse_cc_lock_sha(pair.lock)
    } else {
        BTreeMap::new()
    };
    check_maps(pair.eco, &deps, &pkgs, &cc_lock_sha, stdout, stderr)
}

fn located(error: DepcheckError, lock: &Path) -> DxError {
    if !error.is_in_lock() {
        return error.into();
    }
    let path = lock.display().to_string();
    let line = error.line();
    DxError::from(error)
        .with_context(&path)
        .with_location(Some(Location::new(path).with_line(line)))
}

fn check_pnpm(
    deps: &BTreeMap<String, DepInfo>,
    manifest: &Path,
    lock_path: &Path,
) -> Result<Vec<String>, DepcheckError> {
    let key = js::pnpm_importer_key(manifest, lock_path)?;
    let lock = js::parse_pnpm_lock(lock_path)?;
    let Some(importer) = lock.importer(&key) else {
        return Err(DepcheckError::LockParse(format!(
            "no importer '{key}' (lock has: {})",
            lock.importer_keys().join(", ")
        )));
    };
    js::pnpm_failures(deps, importer, &lock)
}

#[inline]
pub fn cmd_consistency(
    eco: Language,
    manifest: &Path,
    lock: &Path,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), DxError> {
    check_pair(lock_pair(eco, manifest, lock), stdout, stderr)
}

#[inline]
pub fn cmd_locks(
    locks: &WorkspaceLocks<'_>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), DxError> {
    let mut worst: Option<DxError> = None;
    for result in [
        check_pair(
            lock_pair(Language::Rust, locks.cargo_manifest, locks.cargo_lock),
            stdout,
            stderr,
        ),
        check_pair(
            lock_pair(Language::Python, locks.uv_manifest, locks.uv_lock),
            stdout,
            stderr,
        ),
        check_pair(
            lock_pair(Language::Js, locks.pnpm_manifest, locks.pnpm_lock),
            stdout,
            stderr,
        ),
        check_pair(
            lock_pair(Language::Go, locks.go_manifest, locks.go_lock),
            stdout,
            stderr,
        ),
        check_pair(
            Pair {
                eco: Language::Java,
                load_deps: maven_deps,
                load_pkgs: maven_lock,
                lock: locks.maven_lock,
                manifest: locks.maven_artifacts,
            },
            stdout,
            stderr,
        ),
        check_pair(
            lock_pair(Language::Csharp, locks.paket_manifest, locks.paket_lock),
            stdout,
            stderr,
        ),
        check_pair(
            lock_pair(Language::Ruby, locks.ruby_manifest, locks.ruby_lock),
            stdout,
            stderr,
        ),
    ] {
        if let Err(error) = result
            && worst
                .as_ref()
                .is_none_or(|w| error.exit_code() > w.exit_code())
        {
            worst = Some(error);
        }
    }
    worst.map_or(Ok(()), Err)
}

fn load_lock(eco: Language, lock: &Path) -> Result<LockVersions, DepcheckError> {
    match eco {
        Language::Rust => rust::parse_rust_lock(lock),
        Language::Python => python::parse_python_lock(lock),
        Language::Js | Language::Ts => Err(DepcheckError::LockParse(
            "pnpm locks are read per importer".to_owned(),
        )),
        Language::Go => single(go::parse_go_lock(lock)),
        Language::Java | Language::Kotlin | Language::Scala => single(jvm::parse_jvm_lock(lock)),
        Language::Csharp | Language::Fsharp => single(dotnet::parse_paket_lock(lock)),
        Language::Ruby => single(ruby::parse_ruby_lock(lock)),
        Language::Cc => single(cc::parse_cc_lock(lock)),
        Language::Perl => single(perl::parse_perl_lock(lock)),
        Language::Zig => single(zig::parse_zig_lock(lock)),
        Language::Julia => single(julia::parse_julia_lock(lock)),
        Language::Dart => dart::parse_dart_lock(lock),
        Language::Php => single(php::parse_php_lock(lock)),
        Language::Elixir | Language::Erlang => single(beam::parse_hex_lock(lock)),
        Language::Fortran => single(fortran::parse_fortran_lock(lock)),
        Language::Dlang => single(dlang::parse_d_lock(lock)),
        Language::Haskell => haskell::parse_haskell_lock(lock),
        Language::Swift => single(swift::parse_swift_lock(lock)),
        Language::Powershell => single(powershell::parse_powershell_lock(lock)),
        Language::Lua => single(lua::parse_lua_lock(lock)),
        Language::Ocaml => single(ocaml::parse_ocaml_lock(lock)),
        Language::Ansible => single(ansible::parse_ansible_lock(lock)),
    }
}

pub(crate) fn load_manifest(
    eco: Language,
    manifest: &Path,
) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    parse_manifest(eco, manifest, &manifest_text(manifest)?)
}

pub(crate) fn load_own(
    eco: Language,
    manifest: &Path,
) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    own_deps(eco, manifest, &manifest_text(manifest)?)
}

#[inline]
pub fn own_deps(
    eco: Language,
    manifest: &Path,
    text: &str,
) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    let mut deps = parse_manifest(eco, manifest, text)?;
    deps.retain(|_, dep| !dep.peer);
    Ok(deps)
}

fn parse_manifest(
    eco: Language,
    manifest: &Path,
    text: &str,
) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    match eco {
        Language::Rust => rust::parse_rust_manifest(text),
        Language::Python => python::parse_python_manifest(text),
        Language::Js | Language::Ts => js::parse_js_manifest(text),
        Language::Go => go::parse_go_manifest(text),
        Language::Java | Language::Kotlin | Language::Scala => jvm::parse_jvm_manifest(text),
        Language::Csharp | Language::Fsharp => dotnet::parse_dotnet_manifest(text),
        Language::Cc => cc::parse_cc_manifest(text),
        Language::Ruby => ruby::parse_ruby_manifest(text),
        Language::Perl => perl::parse_perl_manifest(text),
        Language::Zig => zig::parse_zig_manifest(text),
        Language::Julia => julia::parse_julia_manifest(text),
        Language::Dart => dart::parse_dart_manifest(text),
        Language::Php => php::parse_php_manifest(text),
        Language::Elixir => beam::parse_elixir_manifest(text),
        Language::Erlang => beam::parse_erlang_manifest(text),
        Language::Fortran => fortran::parse_fortran_manifest(text),
        Language::Dlang => dlang::parse_d_manifest(manifest, text),
        Language::Haskell => haskell::parse_haskell_manifest(text),
        Language::Swift => swift::parse_swift_manifest(text),
        Language::Powershell => powershell::parse_powershell_manifest(text),
        Language::Lua => lua::parse_lua_manifest(text),
        Language::Ocaml => ocaml::parse_ocaml_manifest(text),
        Language::Ansible => ansible::parse_ansible_manifest(text),
    }
}

pub(crate) fn lock_pair<'a>(eco: Language, manifest: &'a Path, lock: &'a Path) -> Pair<'a> {
    Pair {
        eco,
        load_deps: match eco {
            Language::Csharp | Language::Fsharp => dotnet_groups,
            _ => load_own,
        },
        load_pkgs: load_lock,
        lock,
        manifest,
    }
}

fn dotnet_groups(
    _eco: Language,
    manifest: &Path,
) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    dotnet::parse_dotnet_groups(&manifest_text(manifest)?)
}

fn maven_deps(
    _eco: Language,
    artifacts: &Path,
) -> Result<BTreeMap<String, DepInfo>, DepcheckError> {
    jvm::parse_maven_artifacts_list(artifacts)
}

fn maven_lock(_eco: Language, lock: &Path) -> Result<LockVersions, DepcheckError> {
    single(jvm::parse_jvm_lock(lock))
}

fn report(
    eco: Language,
    declared: usize,
    failures: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), DxError> {
    if !failures.is_empty() {
        for failure in failures {
            writeln!(stderr, "depcheck: FAIL: consistency: {failure}").unwrap_or_default();
        }
        return Err(DxError::failure(format!(
            "{} consistency failures ({})",
            failures.len(),
            eco.name()
        )));
    }
    writeln!(
        stdout,
        "depcheck: OK: consistency: {} lock ({})",
        counted(declared, "declaration matches", "declarations match"),
        eco.name()
    )
    .unwrap_or_default();
    Ok(())
}

pub(crate) fn reported(stderr: &mut dyn Write, error: DxError) -> DxError {
    writeln!(stderr, "depcheck: ERROR: {error}").unwrap_or_default();
    error
}

fn single(
    pkgs: Result<BTreeMap<String, String>, DepcheckError>,
) -> Result<LockVersions, DepcheckError> {
    Ok(pkgs?
        .into_iter()
        .map(|(key, value)| (key, vec![value]))
        .collect())
}
