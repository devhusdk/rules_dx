use crate::constants::{
    AMBIENT_TOOLS, COMMAND_LINE_LIMIT, HOME_RC, LEAKS_PACKAGE, SCHEMA, WINDOWS_RUNS, shim,
    shim_name,
};
use crate::evidence::{check_coverage, coverage_sources, lint_counts};
use crate::isolation::{AclGroup, Isolation};
use crate::manifest::{Expect, HostPaths, Manifest, Net, failure_probe_name, set};
use crate::paths::{
    action_path, ambient_is_masked, ambient_shim_path, applets_dir, host_bash, markers,
    miss_marker, msvc_denies_apply, network_evidence, real_home, windows_dir, windows_msvc_denies,
};
use crate::probes::{
    ambient_tools, artifacts, built_query, capture, leak_flags, passwd_home, real_ids, timeline,
    unique_machines,
};
use crate::session::{DxRun, Probe, Session};
use crate::startup::{
    check_windows_sh, command_line_batches, detected_windows_sh, external_dirs, host,
    isolation_check_result, isolation_check_script, local_rule_repo, preflight_argv,
    preflight_error, quoted_len, refetch_candidates, show_repo_rules, windows_output_base,
};
use crate::workspace::{
    bazel_real, copy, executable, find_bazelisk, git, materialize, read_head, relocatable, write,
};
use core::sync::atomic::Ordering;
use dx_nested::record;
use dx_path::host::Os;
use serde_json::Value;
use serde_json::json;
use std::collections::BTreeMap;
use std::env;
use std::env::consts::ARCH;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Command;
use std::time::Instant;

// LCOV_EXCL_START - reason: runs only inside the isolated qualification, issue: 1758
#[inline]
pub fn preflight(isolation: &Isolation) -> Result<(), String> {
    let probe: Vec<String> = preflight_argv(Os::host())
        .iter()
        .map(|arg| (*arg).to_owned())
        .collect();
    let outcome = capture(isolation.command(Os::host(), Net::Denied, &probe))?;
    if outcome.exit != 0i32 {
        return Err(preflight_error(&outcome));
    }
    Ok(())
}

#[inline]
pub fn isolation_check(
    isolation: &Isolation,
    bash: Option<&Path>,
    script: &Path,
) -> Result<(), String> {
    let denies: Vec<(PathBuf, bool)> = isolation
        .denies
        .iter()
        .map(|deny| (deny.clone(), deny.is_dir()))
        .collect();
    write(script, &isolation_check_script(&denies, bash)?)?;
    let probe = vec![
        "cmd.exe".to_owned(),
        "/c".to_owned(),
        script.to_string_lossy().into_owned(),
    ];
    let outcome = capture(isolation.command(Os::host(), Net::Denied, &probe))?;
    isolation_check_result(&outcome, bash)
}

pub(crate) fn windows_run_name(run: u32) -> String {
    format!("dx-hermetic-{}-{run}", process::id())
}

#[must_use]
#[inline]
pub fn windows_run_account(name: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("dxh-{hash:016x}")
}

#[must_use]
#[inline]
pub fn windows_own_run_accounts() -> Vec<String> {
    (0..WINDOWS_RUNS.load(Ordering::Relaxed))
        .map(|run| windows_run_account(&windows_run_name(run)))
        .collect()
}

pub(crate) fn host_msvc_denies(os: Os, msvc: bool) -> Vec<PathBuf> {
    if !msvc_denies_apply(os, msvc) {
        return Vec::new();
    }
    let drive = env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    let program_files = windows_dir("ProgramFiles", || {
        Some(PathBuf::from(format!(r"{drive}\Program Files")))
    });
    let program_files_x86 = windows_dir("ProgramFiles(x86)", || {
        Some(PathBuf::from(format!(r"{drive}\Program Files (x86)")))
    });
    windows_msvc_denies(program_files.as_deref(), program_files_x86.as_deref())
}

#[must_use]
#[inline]
pub fn qualify(manifest: Manifest, root: &Path, out: &Path) -> Value {
    let label = manifest.label.clone();
    let mut evidence = json!({
        "schema": SCHEMA,
        "qualification": label,
        "languages": manifest.languages,
        "host": host(),
        "result": "failed",
    });
    let mut session = None;
    let outcome = run_all(manifest, root, out, &mut evidence, &mut session);
    if let Some(finished) = session {
        set(&mut evidence, "probes", json!(finished.probes));
    }
    match outcome {
        Ok(()) => set(&mut evidence, "result", json!("qualified")),
        Err(err) => set(&mut evidence, "error", json!(err)),
    }
    evidence
}

#[inline]
pub fn source_tree(manifest: &Manifest) -> Result<PathBuf, String> {
    fs::canonicalize(&manifest.module_file)
        .map(|real| dx_path::without_verbatim(&real))
        .map_err(|err| format!("cannot resolve the rules_dx source tree: {err}"))?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "rules_dx MODULE.bazel has no parent".to_owned())
}

#[must_use]
#[inline]
pub fn lock_differs(committed: &str, pinned: &str) -> bool {
    committed.replace("\r\n", "\n") != pinned.replace("\r\n", "\n")
}

fn run_all(
    manifest: Manifest,
    root: &Path,
    out: &Path,
    evidence: &mut Value,
    slot: &mut Option<Session>,
) -> Result<(), String> {
    let source = source_tree(&manifest)?;
    let commit = git(&source, &["rev-parse", "HEAD"])?;
    let changes = git(&source, &["status", "--porcelain"])?;
    set(
        evidence,
        "rules_dx",
        json!({"commit": commit, "dirty": !changes.is_empty(), "changes": changes, "source": source}),
    );
    let found = find_bazelisk(
        Os::host(),
        env::var("DX_HERMETIC_BAZELISK").ok().as_deref(),
        &env::var("PATH").unwrap_or_default(),
    )?;
    fs::create_dir_all(root.join("bin"))
        .map_err(|err| format!("cannot create {}: {err}", root.display()))?;
    let bazelisk = root
        .join("bin")
        .join(dx_path::host::host_filename("bazelisk"));
    copy(&found, &bazelisk)?;
    executable(&bazelisk)?;
    let shim_dir = root.join("bin").join("shims");
    let shim_path = root.join("bin").join(shim_name(Os::host()));
    write(&shim_path, shim(Os::host()))?;
    executable(&shim_path)?;
    let passwd = fs::read_to_string("/etc/passwd").unwrap_or_default();
    let real_home = real_home(
        Os::host(),
        env::var_os("USERPROFILE").map(PathBuf::from),
        real_ids(Os::host())
            .ok()
            .and_then(|(uid, _)| passwd_home(&passwd, uid)),
        env::var_os("HOME").map(PathBuf::from),
    );
    let keep = vec![root.to_path_buf(), out.to_path_buf(), source.clone()];
    let host = HostPaths::detect(Os::host());
    let mut isolation = Isolation::plan_with(
        Os::host(),
        &host,
        real_ids(Os::host())?,
        &shim_path,
        &keep,
        real_home.as_deref(),
    )?;
    isolation
        .denies
        .extend(host_msvc_denies(Os::host(), manifest.is_msvc()));
    let acl_started = Instant::now();
    let _acl_group = if cfg!(windows) {
        Some(AclGroup::setup(
            &mut isolation,
            &format!("dxh-{}", process::id()),
            out,
        )?)
    } else {
        None
    };
    timeline(
        out,
        &format!("acl setup: {}s", acl_started.elapsed().as_secs()),
    );
    let ambient = ambient_tools(&host.tool_dirs, AMBIENT_TOOLS)
        .into_iter()
        .find(|entry| {
            let path = &entry.1;
            ambient_is_masked(Os::host(), &isolation.tools, &isolation.sdk_dirs, path)
        })
        .map(|(name, _)| name)
        .ok_or("no ambient compiler or interpreter on this host for the ambient-tool probe")?;
    if let Some(ambient_shim) = ambient_shim_path(Os::host(), &shim_dir, &ambient) {
        write(&ambient_shim, shim(Os::host()))?;
    }
    let applets = applets_dir(Os::host(), || dx_testing::env_files("DX_COREUTILS"))?;
    let path = action_path(
        Os::host(),
        env::var("SystemRoot").ok().as_deref(),
        Some(&shim_dir),
        &applets,
    );
    let bash = host_bash(
        Os::host(),
        env::var_os("BAZEL_SH").map(PathBuf::from).as_deref(),
        &env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned()),
        env::var("ProgramFiles").ok().as_deref(),
        &env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned()),
    )?;
    set(
        evidence,
        "isolation",
        json!({
            "network": network_evidence(Os::host()),
            "path": path,
            "masked_tools": isolation.tools,
            "masked_sdk_dirs": isolation.sdk_dirs,
            "masked_home": isolation.home_dirs.iter().chain(&isolation.home_files).collect::<Vec<_>>(),
            "ambient_probe_tool": ambient,
            "bash": bash,
            "denied_dirs": isolation.denies,
            "acl_scope": isolation.group.as_ref().map(|_| "group"),
        }),
    );
    let check_started = Instant::now();
    if cfg!(windows) {
        isolation_check(
            &isolation,
            bash.as_deref(),
            &root.join("bin").join("isolation_check.cmd"),
        )?;
    } else {
        preflight(&isolation)?;
    }
    timeline(
        out,
        &format!(
            "isolation check ({} deny paths): {}s",
            isolation.denies.len(),
            check_started.elapsed().as_secs()
        ),
    );
    let workspace = root.join(&manifest.workspace_dir);
    set(
        evidence,
        "consumer",
        json!({
            "module": manifest.module,
            "repo_name": manifest.repo_name,
            "workspace": workspace,
            "patterns": manifest.patterns,
        }),
    );
    if let Some((name, producer)) = manifest.compiler.as_ref() {
        set(
            evidence,
            "compiler",
            json!({"name": name, "producer": producer}),
        );
    }
    let session = slot.insert(Session {
        applets,
        bash,
        bazel: bazelisk.clone(),
        bazelisk,
        bazelisk_home: root.join("bazelisk"),
        isolation,
        manifest,
        out: out.to_path_buf(),
        probes: Vec::new(),
        root: root.to_path_buf(),
        source,
        workspace,
    });
    let clean_home = root.join("home");
    let planted_home = root.join("home-planted");
    fs::create_dir_all(&clean_home)
        .map_err(|err| format!("cannot create {}: {err}", clean_home.display()))?;
    let materialize_started = Instant::now();
    materialize(
        &session.manifest,
        &session.workspace,
        &session.source,
        &ambient,
    )?;
    if cfg!(windows) {
        let printed = capture({
            let mut command = Command::new(&session.bazelisk);
            let _unused28 = command
                .env_clear()
                .envs(session.windows_env(Os::host(), &clean_home, &path))
                .current_dir(&session.workspace)
                .arg("--print_env");
            command
        })?;
        if printed.exit != 0i32 {
            return Err(format!("bazelisk --print_env failed: {}", printed.stderr));
        }
        let bazel = bazel_real(&printed.stdout)?;
        if !bazel.is_file() {
            return Err(format!(
                "bazelisk --print_env resolved {}, which does not exist",
                bazel.display()
            ));
        }
        let head = read_head(&bazel)?;
        if !relocatable(&head) {
            return Err(format!(
                "{} has no relocation table; an AppContainer must relocate it (error 623)",
                bazel.display()
            ));
        }
        session.bazel = bazel;
    }
    timeline(
        out,
        &format!("materialize: {}s", materialize_started.elapsed().as_secs()),
    );
    write(&planted_home.join(".bazelrc"), HOME_RC)?;
    let repos = root.join("repos");
    let empty_repos = root.join("repos-empty");
    fs::create_dir_all(&empty_repos)
        .map_err(|err| format!("cannot create {}: {err}", empty_repos.display()))?;
    let cold = root.join("cold");
    let warm = root.join("warm");
    let miss = root.join("miss");
    let patterns = session.manifest.patterns.clone();
    let coverage = session.manifest.coverage.clone();
    let failures = session.manifest.failures.clone();
    let leak = |name: &str| vec![format!("//{LEAKS_PACKAGE}:{name}")];
    if session.manifest.fetch_fails {
        let download_log = root.join("downloads.log");
        for (label, marker) in failures {
            let _unused29 = session.run(&Probe {
                command: "build",
                expect: Expect::Fail(marker),
                extra: vec![format!(
                    "--experimental_workspace_rules_log_file={}",
                    download_log.display()
                )],
                home: &clean_home,
                name: failure_probe_name(&label),
                net: Net::Denied,
                output_root: &cold,
                repos: &repos,
                targets: vec![label],
            })?;
        }
        let downloaded = record::downloads(&fs::read(&download_log).unwrap_or_default());
        set(evidence, "downloads", json!(downloaded));
        return Ok(());
    }
    if session.manifest.generate {
        let _unused30 = session.run_dx(&DxRun {
            command: "generate",
            home: &clean_home,
            name: "dx_generate",
            net: Net::Allowed,
            output_root: &cold,
            repos: &repos,
            targets: &patterns,
        })?;
    }
    let _unused31 = session.run(&Probe {
        command: "build",
        expect: Expect::Pass,
        extra: vec!["--nobuild".to_owned()],
        home: &clean_home,
        name: "fetch".to_owned(),
        net: Net::Allowed,
        output_root: &cold,
        repos: &repos,
        targets: patterns.clone(),
    })?;
    if !coverage.is_empty() {
        let mut fetched = coverage.clone();
        fetched.push(format!(
            "@{}//dx:generate_check",
            session.manifest.repo_name
        ));
        let _unused32 = session.run(&Probe {
            command: "build",
            expect: Expect::Pass,
            extra: vec![
                "--nobuild".to_owned(),
                "--collect_code_coverage".to_owned(),
                "--combined_report=lcov".to_owned(),
            ],
            home: &clean_home,
            name: "fetch_coverage".to_owned(),
            net: Net::Allowed,
            output_root: &cold,
            repos: &repos,
            targets: fetched,
        })?;
    }
    let version = capture({
        let mut command = Command::new(&session.bazelisk);
        let _unused33 = command
            .env_clear()
            .env("HOME", &clean_home)
            .env("PATH", &path)
            .env("BAZELISK_HOME", &session.bazelisk_home)
            .envs(session.windows_env(Os::host(), &clean_home, &path))
            .current_dir(&session.workspace)
            .arg("--version");
        command
    })?;
    set(
        evidence,
        "bazel",
        json!({
            "version": version.stdout.trim(),
            "bazelisk": found,
            "isolated": session.bazel,
        }),
    );
    let _unused34 = session.run(&Probe {
        command: "test",
        expect: Expect::Pass,
        extra: vec![
            "--repository_disable_download".to_owned(),
            "--test_output=errors".to_owned(),
        ],
        home: &clean_home,
        name: "hermetic_test".to_owned(),
        net: Net::Denied,
        output_root: &warm,
        repos: &repos,
        targets: session.hermetic_test_targets(),
    })?;
    let query = clean_home.join("artifacts.query");
    write(&query, &built_query(&patterns))?;
    let listed = session.run(&Probe {
        command: "cquery",
        expect: Expect::Pass,
        extra: vec![
            "--output=files".to_owned(),
            format!("--query_file={}", query.display()),
        ],
        home: &clean_home,
        name: "artifacts".to_owned(),
        net: Net::Denied,
        output_root: &warm,
        repos: &repos,
        targets: Vec::new(),
    })?;
    let built = artifacts(&session.workspace, &listed.stdout)?;
    set(
        evidence,
        "target",
        json!({"machines": unique_machines(&built)}),
    );
    set(
        evidence,
        "exec",
        json!({"os": Os::host().as_str(), "arch": ARCH}),
    );
    set(evidence, "artifacts", json!(built));
    let (ambient_marker, network_marker, home_marker) = markers(Os::host());
    for (name, marker) in [
        ("ambient_tool", ambient_marker),
        ("network", network_marker),
        ("home_config", home_marker),
    ] {
        let _unused35 = session.run(&Probe {
            command: "build",
            expect: Expect::Fail(marker.to_owned()),
            extra: leak_flags(Os::host(), name),
            home: &clean_home,
            name: name.to_owned(),
            net: Net::Denied,
            output_root: &cold,
            repos: &repos,
            targets: leak(name),
        })?;
    }
    let _unused36 = session.run(&Probe {
        command: "build",
        expect: Expect::Pass,
        extra: Vec::new(),
        home: &planted_home,
        name: "home_config_control".to_owned(),
        net: Net::Denied,
        output_root: &cold,
        repos: &repos,
        targets: leak("home_config"),
    })?;
    let refetch_log = root.join("refetch.log");
    let _unused37 = session.run(&Probe {
        command: "build",
        expect: Expect::Pass,
        extra: vec![format!(
            "--experimental_workspace_rules_log_file={}",
            refetch_log.display()
        )],
        home: &clean_home,
        name: "no_refetch".to_owned(),
        net: Net::Denied,
        output_root: &warm,
        repos: &repos,
        targets: patterns.clone(),
    })?;
    let module = fs::read_to_string(session.workspace.join("MODULE.bazel")).unwrap_or_default();
    let mut refetched = refetch_candidates(
        record::contexts(&fs::read(&refetch_log).unwrap_or_default()),
        &module,
    );
    if !refetched.is_empty() {
        let names: Vec<String> = refetched
            .iter()
            .filter_map(|context| context.strip_prefix("repository "))
            .map(str::to_owned)
            .collect();
        let rules_repos = root.join("refetch_rules_repos");
        let refetch_probe = |name: String, targets: Vec<String>| Probe {
            command: "mod",
            expect: Expect::Pass,
            extra: vec!["--output=streamed_jsonproto".to_owned()],
            home: &clean_home,
            name,
            net: Net::Allowed,
            output_root: &cold,
            repos: &rules_repos,
            targets,
        };
        let fixed_len = session
            .bazel_tail(&refetch_probe(String::new(), vec!["show_repo".to_owned()]))
            .iter()
            .map(|arg| quoted_len(arg) + 1)
            .sum();
        let mut rules = BTreeMap::new();
        for (index, batch) in command_line_batches(fixed_len, &names, COMMAND_LINE_LIMIT)
            .into_iter()
            .enumerate()
        {
            let mut targets = vec!["show_repo".to_owned()];
            targets.extend(batch);
            let shown = session.run(&refetch_probe(format!("refetch_rules_{index}"), targets))?;
            rules.extend(show_repo_rules(&shown.stdout));
        }
        let externals = [
            external_dirs(Os::host(), &warm),
            external_dirs(Os::host(), &cold),
        ]
        .concat();
        refetched.retain(|context| !local_rule_repo(context, &rules, &externals));
    }
    if !refetched.is_empty() {
        return Err(format!(
            "a restarted server refetched repositories: {refetched:?}"
        ));
    }
    if !coverage.is_empty() {
        let _unused38 = session.run(&Probe {
            command: "coverage",
            expect: Expect::Pass,
            extra: vec![
                "--combined_report=lcov".to_owned(),
                "--test_output=errors".to_owned(),
            ],
            home: &clean_home,
            name: "coverage".to_owned(),
            net: Net::Denied,
            output_root: &warm,
            repos: &repos,
            targets: coverage,
        })?;
        let report_path = session
            .workspace
            .join("bazel-out/_coverage/_coverage_report.dat");
        let report = fs::read_to_string(&report_path)
            .map_err(|err| format!("cannot read {}: {err}", report_path.display()))?;
        write(&out.join("coverage.lcov"), &report)?;
        let sources = coverage_sources(&report)?;
        set(
            evidence,
            "coverage",
            json!({
                "report": "coverage.lcov",
                "sources": sources
                    .iter()
                    .map(|covered| json!({
                        "path": covered.path,
                        "lines_found": covered.lines_found,
                        "lines_hit": covered.lines_hit,
                    }))
                    .collect::<Vec<_>>(),
            }),
        );
        check_coverage(&sources, &session.manifest)?;
        if cfg!(windows) {
            let output_base = PathBuf::from(windows_output_base(&warm));
            let detected = detected_windows_sh(&output_base);
            set(evidence, "sh_toolchain", json!(detected));
            let system_root = env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
            if let Some(found_sh) = detected.as_deref() {
                check_windows_sh(found_sh, &system_root)?;
            }
        }
        let coverage_targets = session.manifest.coverage.clone();
        for (name, command, dir) in [
            ("dx_generate_check", "generate", &warm),
            ("dx_coverage", "coverage", &warm),
        ] {
            let _unused39 = session.run_dx(&DxRun {
                command,
                home: &clean_home,
                name,
                net: Net::Denied,
                output_root: dir,
                repos: &repos,
                targets: &coverage_targets,
            })?;
        }
    }
    if !session.manifest.lint_findings.is_empty() {
        let lint = session.run_dx(&DxRun {
            command: "lint",
            home: &clean_home,
            name: "dx_lint",
            net: Net::Denied,
            output_root: &warm,
            repos: &repos,
            targets: &["//...".to_owned()],
        })?;
        let counts = lint_counts(&lint.stdout);
        if lint.exit == 1i32 && counts.is_empty() {
            return Err("dx lint exited 1 without reporting a finding".to_owned());
        }
        set(evidence, "lint", json!(counts));
    }
    for (label, marker) in failures {
        let _unused40 = session.run(&Probe {
            command: "build",
            expect: Expect::Fail(marker),
            extra: Vec::new(),
            home: &clean_home,
            name: failure_probe_name(&label),
            net: Net::Denied,
            output_root: &warm,
            repos: &repos,
            targets: vec![label],
        })?;
    }
    let _unused41 = session.run(&Probe {
        command: "build",
        expect: Expect::Fail(miss_marker(Os::host()).to_owned()),
        extra: Vec::new(),
        home: &clean_home,
        name: "cache_miss".to_owned(),
        net: Net::Denied,
        output_root: &miss,
        repos: &empty_repos,
        targets: patterns,
    })?;
    Ok(())
}
// LCOV_EXCL_STOP - reason: end isolated qualification, issue: 1758
