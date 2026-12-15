#![cfg(windows)]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{PoisonError, RwLock, RwLockReadGuard};

use dx_path::host::Os;
use dx_testing::CommandExt as _;
use hermetic::{AclGroup, Isolation, Net, WINDOWS_DENIED_MARKER, capture};

const OUTSIDE: &str = "1.1.1.1:443";

static HOST_ACLS: RwLock<()> = RwLock::new(());

fn shared() -> RwLockReadGuard<'static, ()> {
    HOST_ACLS.read().unwrap_or_else(PoisonError::into_inner)
}

struct Scene {
    granted: PathBuf,
    isolation: Isolation,
    probe: PathBuf,
    root: PathBuf,
    ungranted: PathBuf,
}

fn scene(name: &str) -> Result<Scene, String> {
    let tmp = PathBuf::from(
        std::env::var("TEST_TMPDIR")
            .map_err(|err| format!("TEST_TMPDIR is set under Bazel: {err}"))?,
    );
    let root = tmp.join(format!("appcontainer probe {name}"));
    if !hermetic::remove_root(&root) {
        return Err(format!("{} could not be removed", root.display()));
    }
    let granted = root.join("granted");
    let ungranted = root.join("ungranted");
    std::fs::create_dir_all(&granted).map_err(|err| format!("granted dir: {err}"))?;
    std::fs::create_dir_all(&ungranted).map_err(|err| format!("ungranted dir: {err}"))?;
    let built = dx_testing::env_file("DX_HERMETIC_WINDOWS_PROBE");
    let probe = granted.join("probe.exe");
    let _unused1 = std::fs::copy(built, &probe).map_err(|err| format!("copy the probe: {err}"))?;
    let launcher = dx_testing::env_file("DX_HERMETIC_APPCONTAINER");
    let isolation = Isolation {
        denies: vec![ungranted.clone()],
        grants: vec![granted.clone()],
        launcher,
        ..Isolation::default()
    };
    Ok(Scene {
        granted,
        isolation,
        probe,
        root,
        ungranted,
    })
}

impl Scene {
    fn run(&self, net: Net, steps: &[&[&str]]) -> Result<Vec<String>, String> {
        let mut command = vec![self.probe.to_string_lossy().into_owned()];
        for (index, step) in steps.iter().enumerate() {
            if index > 0 {
                command.push("+".to_owned());
            }
            command.extend(step.iter().map(|arg| (*arg).to_owned()));
        }
        let outcome = capture(self.isolation.command(Os::host(), net, &command))?;
        (0..steps.len())
            .map(|index| {
                let prefix = format!("step {index}: ");
                outcome
                    .stdout
                    .lines()
                    .find_map(|line| line.strip_prefix(prefix.as_str()))
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        format!(
                            "step {index} did not report (exit {}): {}{}",
                            outcome.exit, outcome.stdout, outcome.stderr
                        )
                    })
            })
            .collect()
    }
}

fn assert_ok(result: &str) {
    assert!(result.starts_with("ok "), "{result}");
}

fn assert_failed(result: &str) {
    assert!(result.starts_with("error: "), "{result}");
}

fn assert_network_denied(result: &str) {
    assert!(
        result.starts_with("error: ") && result.contains(WINDOWS_DENIED_MARKER),
        "{result}"
    );
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn network_denied_blocks_outbound_names_and_the_resolver_port_but_keeps_loopback() {
    let _shared = shared();
    let scene = scene("denied").expect("scene");
    let results = scene
        .run(
            Net::Denied,
            &[
                &["connect", OUTSIDE],
                &["resolve", "example.com"],
                &["connect", "127.0.0.1:53"],
                &["loopback"],
                &["parent"],
            ],
        )
        .expect("probe runs");
    assert_network_denied(&results[0]);
    assert_failed(&results[1]);
    assert_network_denied(&results[2]);
    assert_ok(&results[3]);
    assert_ok(&results[4]);
}

#[test]
fn files_are_visible_only_where_granted() {
    let _shared = shared();
    let scene = scene("files").expect("scene");
    let secret = scene.ungranted.join("secret.txt");
    std::fs::write(&secret, "hidden").expect("secret");
    let open = scene.granted.join("open.txt");
    std::fs::write(&open, "visible").expect("open");
    let results = scene
        .run(
            Net::Denied,
            &[&["read", &text(&secret)], &["read", &text(&open)]],
        )
        .expect("probe runs");
    assert_failed(&results[0]);
    assert_eq!(results[1], "ok \"visible\"");
}

#[test]
fn a_group_set_up_once_denies_its_members_until_teardown() {
    let _shared = shared();
    let mut scene = scene("group").expect("scene");
    let secret = scene.ungranted.join("secret.txt");
    std::fs::write(&secret, "hidden").expect("secret");
    let open = scene.granted.join("open.txt");
    std::fs::write(&open, "visible").expect("open");
    let mut trail = Trail::new(&scene).expect("trail");
    let name = format!("dxh-{}-test", std::process::id());
    let out = scene.root.join("out");
    let group = AclGroup::setup(&mut scene.isolation, &name, &out).expect("group setup");
    let _unused1 = trail.mark("group set up").expect("mark");
    let timeline = std::fs::read_to_string(out.join("logs").join("timeline.log")).unwrap();
    assert!(timeline.contains("acl deny "), "{timeline}");
    assert!(icacls(&scene.granted).expect("icacls").contains(&name));
    assert!(
        icacls(&scene.ungranted)
            .expect("icacls")
            .contains("dxh-host")
    );
    let results = scene
        .run(
            Net::Denied,
            &[&["read", &text(&secret)], &["read", &text(&open)]],
        )
        .expect("probe runs");
    assert_failed(&results[0]);
    assert_eq!(results[1], "ok \"visible\"");
    drop(group);
    let _unused2 = trail.mark("group dropped").expect("mark");
    let dropped = std::fs::read_to_string(out.join("logs").join("timeline.log")).unwrap();
    assert!(dropped.contains("acl revoke "), "{dropped}");
    assert!(
        icacls(&scene.ungranted)
            .expect("icacls")
            .contains("dxh-host")
    );
    let again = AclGroup::setup(&mut scene.isolation, &name, &out).expect("second group setup");
    let again_timeline = std::fs::read_to_string(out.join("logs").join("timeline.log")).unwrap();
    assert!(
        again_timeline.contains(&format!("acl deny {}: present", text(&scene.ungranted))),
        "{again_timeline}"
    );
    let _unused3 = trail.mark("second group set up").expect("mark");
    drop(again);
    let _unused4 = trail.mark("second group dropped").expect("mark");
    remove_host_denies(&scene.isolation).expect("remove host denies");
    let _unused5 = trail.mark("host denies removed").expect("mark");
    trail.assert_restored().expect("ACL trail restored");
}

fn remove_host_denies(isolation: &Isolation) -> Result<(), String> {
    let removed = capture(isolation.windows_host_command("--remove-host-denies"))?;
    if removed.exit != 0 {
        return Err(format!(
            "--remove-host-denies exited {}: {}",
            removed.exit, removed.stderr
        ));
    }
    Ok(())
}

#[test]
fn stale_groups_are_removed_when_a_new_group_is_set_up() {
    let _alone = HOST_ACLS.write().unwrap_or_else(PoisonError::into_inner);
    let mut scene = scene("stale group").expect("scene");
    let mut trail = Trail::new(&scene).expect("trail");
    let mut child = std::process::Command::new(std::env::current_exe().expect("exe"))
        .arg("--list")
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("the test binary starts");
    let dead = child.id();
    let _unused1 = child.wait().expect("the test binary exits");
    let stale = format!("dxh-{dead}-sweep");
    let out = scene.root.join("out");
    let _stale = core::mem::ManuallyDrop::new(
        AclGroup::setup(&mut scene.isolation, &stale, &out).expect("stale group setup"),
    );
    let _unused2 = trail.mark("stale group set up").expect("mark");
    assert!(icacls(&scene.granted).expect("icacls").contains(&stale));
    let fresh = format!("dxh-{}-sweep", std::process::id());
    drop(AclGroup::setup(&mut scene.isolation, &fresh, &out).expect("fresh group setup"));
    let _unused3 = trail.mark("fresh group set up and dropped").expect("mark");
    remove_host_denies(&scene.isolation).expect("remove host denies");
    let _unused4 = trail.mark("host denies removed").expect("mark");
    trail.assert_restored().expect("ACL trail restored");
    let listed = std::process::Command::new("net")
        .args(["localgroup", stale.as_str()])
        .run_output()
        .expect("net runs");
    assert!(!listed.status.success(), "{stale} is still a local group");
}

struct Trail {
    before: Vec<String>,
    paths: [PathBuf; 3],
    text: String,
}

impl Trail {
    fn assert_restored(&mut self) -> Result<(), String> {
        let now = self.mark("now")?;
        if now != self.before {
            use std::io::Write as _;
            drop(writeln!(std::io::stderr(), "ACL trail:\n{}", self.text));
            return Err(self.text.clone());
        }
        Ok(())
    }

    fn mark(&mut self, step: &str) -> Result<Vec<String>, String> {
        let now: Vec<String> = self
            .paths
            .iter()
            .map(|path| sddl(path))
            .collect::<Result<Vec<String>, String>>()?;
        self.text.extend([step, ":\n"]);
        for (path, sddl) in self.paths.iter().zip(&now) {
            self.text
                .extend(["  ", &path.display().to_string(), " ", sddl.as_str(), "\n"]);
        }
        Ok(now)
    }

    fn new(scene: &Scene) -> Result<Self, String> {
        let mut trail = Self {
            before: Vec::new(),
            paths: [
                scene.root.clone(),
                scene.granted.clone(),
                scene.ungranted.clone(),
            ],
            text: String::new(),
        };
        trail.before = trail.mark("before")?;
        Ok(trail)
    }
}

fn sddl(path: &Path) -> Result<String, String> {
    static SAVED: AtomicUsize = AtomicUsize::new(0);
    let tmp = std::env::var("TEST_TMPDIR")
        .map_err(|err| format!("TEST_TMPDIR is set under Bazel: {err}"))?;
    let file = PathBuf::from(tmp).join(format!(
        "acl-{}.sddl",
        SAVED.fetch_add(1, Ordering::Relaxed)
    ));
    let out = std::process::Command::new("icacls")
        .arg(path)
        .arg("/save")
        .arg(&file)
        .run_output()
        .map_err(|err| format!("icacls runs: {err}"))?;
    let bytes = std::fs::read(&file).map_err(|err| {
        format!(
            "no SDDL for {}: {err}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stdout)
        )
    })?;
    drop(std::fs::remove_file(&file));
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16_lossy(&units)
        .lines()
        .map(|line| line.trim_start_matches('\u{feff}').trim())
        .find(|line| line.starts_with("D:"))
        .map(str::to_owned)
        .ok_or_else(|| format!("no SDDL for {}", path.display()))
}

fn icacls(path: &Path) -> Result<String, String> {
    let out = std::process::Command::new("icacls")
        .arg(path)
        .run_output()
        .map_err(|err| format!("icacls runs: {err}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn icacls_without_run_accounts(path: &Path) -> Result<String, String> {
    Ok(icacls(path)?
        .replacen(&text(path), "", 1)
        .lines()
        .filter(|line| !line.contains("\\dxh-"))
        .collect::<Vec<_>>()
        .join("\n"))
}

#[test]
fn directories_above_a_grant_keep_their_acls() {
    let _shared = shared();
    let scene = scene("above").expect("scene");
    let before = icacls(&scene.root).expect("icacls");
    let canon = scene
        .run(Net::Denied, &[&["canon", &text(&scene.granted)]])
        .expect("probe runs");
    assert_ok(&canon[0]);
    assert_eq!(icacls(&scene.root).expect("icacls"), before);
}

#[test]
fn network_allowed_reaches_the_outside_and_resolves_names() {
    let _shared = shared();
    let results = scene("allowed")
        .expect("scene")
        .run(
            Net::Allowed,
            &[&["connect", OUTSIDE], &["resolve", "example.com"]],
        )
        .expect("probe runs");
    assert_ok(&results[0]);
    assert_ok(&results[1]);
}

#[test]
fn the_msvc_denies_hide_visual_studio_and_restore_its_acls() {
    let _alone = HOST_ACLS.write().unwrap_or_else(PoisonError::into_inner);
    let scene = scene("msvc").expect("scene");
    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let program_files_x86 = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from);
    let denies =
        hermetic::windows_msvc_denies(program_files.as_deref(), program_files_x86.as_deref());
    if denies.is_empty() {
        eprintln!("no Visual Studio or Windows SDK on this host; nothing to deny");
        return;
    }
    let above = scene.root.join("above.txt");
    std::fs::write(&above, "hidden").expect("above");
    let read_before = scene
        .run(Net::Denied, &[&["read", &text(&above)]])
        .expect("probe runs");
    assert!(
        read_before[0].starts_with("error: "),
        "readable before the deny: {}{}",
        read_before[0],
        icacls(&scene.root).expect("icacls")
    );
    let before: Vec<String> = denies
        .iter()
        .map(|dir| icacls_without_run_accounts(dir).expect("icacls"))
        .collect();
    let isolation = Isolation {
        denies: denies.clone(),
        ..scene.isolation.clone()
    };
    hermetic::isolation_check(&isolation, None, &scene.granted.join("check.cmd"))
        .expect("every denied tree is unreadable");
    let after: Vec<String> = denies
        .iter()
        .map(|dir| icacls_without_run_accounts(dir).expect("icacls"))
        .collect();
    assert_eq!(after, before);
    let own = hermetic::windows_own_run_accounts();
    for dir in &denies {
        let listing = icacls(dir).expect("icacls");
        assert!(
            own.iter().all(|account| !listing.contains(account)),
            "{} keeps an ACE of this run: {listing}",
            dir.display()
        );
    }
    let read_after = scene
        .run(Net::Denied, &[&["read", &text(&above)]])
        .expect("probe runs");
    assert!(
        read_after[0].starts_with("error: "),
        "readable after the deny: {}{}",
        read_after[0],
        icacls(&scene.root).expect("icacls")
    );
}

#[test]
fn a_granted_path_listed_as_a_deny_is_reported_readable() {
    let _alone = HOST_ACLS.write().unwrap_or_else(PoisonError::into_inner);
    let mut scene = scene("readable").expect("scene");
    let name = format!("dxh-{}-readable", std::process::id());
    let out = scene.root.join("out");
    let group = AclGroup::setup(&mut scene.isolation, &name, &out).expect("group setup");
    let isolation = Isolation {
        denies: vec![scene.granted.clone()],
        ..scene.isolation.clone()
    };
    let err = hermetic::isolation_check(&isolation, None, &scene.granted.join("check.cmd"))
        .expect_err("a granted path stays readable in group mode");
    assert!(err.contains("is still readable"), "{err}");
    drop(group);
    remove_host_denies(&scene.isolation).expect("remove host denies");
}
