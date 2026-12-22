#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Backend {
    AppContainer,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    EnsureHostDenies,
    RemoveHostDenies,
    Run,
    SetupGroup,
    TeardownGroup,
}

pub(crate) const HOST_GROUP: &str = "dxh-host";

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Config {
    pub backend: Backend,
    pub command: Vec<String>,
    pub denies: Vec<String>,
    pub grants: Vec<String>,
    pub group: Option<String>,
    pub mode: Mode,
    pub name: String,
    pub net: bool,
}

struct Scan {
    backend: Backend,
    command: Option<Vec<String>>,
    denies: Vec<String>,
    grants: Vec<String>,
    host: Option<Mode>,
    managed: Option<(Mode, String)>,
    member_of: Option<String>,
    name: Option<String>,
    net: bool,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
}

fn scan_args(args: &[String]) -> Result<Scan, String> {
    let mut name = None;
    let mut net = false;
    let mut backend = Backend::AppContainer;
    let mut member_of = None;
    let mut managed = None;
    let mut host = None;
    let mut grants = Vec::new();
    let mut denies = Vec::new();
    let mut command = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--name" => name = Some(iter.next().ok_or("--name needs a value")?.clone()),
            "--grant" => grants.push(iter.next().ok_or("--grant needs a path")?.clone()),
            "--deny" => denies.push(iter.next().ok_or("--deny needs a path")?.clone()),
            "--group" => member_of = Some(iter.next().ok_or("--group needs a name")?.clone()),
            "--setup-group" | "--teardown-group" => {
                if managed.is_some() {
                    return Err("only one of --setup-group and --teardown-group".to_owned());
                }
                let mode = if arg == "--setup-group" {
                    Mode::SetupGroup
                } else {
                    Mode::TeardownGroup
                };
                let group = iter
                    .next()
                    .ok_or_else(|| format!("{arg} needs a name"))?
                    .clone();
                managed = Some((mode, group));
            }
            "--ensure-host-denies" | "--remove-host-denies" => {
                if host.is_some() {
                    return Err(
                        "only one of --ensure-host-denies and --remove-host-denies".to_owned()
                    );
                }
                host = Some(if arg == "--ensure-host-denies" {
                    Mode::EnsureHostDenies
                } else {
                    Mode::RemoveHostDenies
                });
            }
            "--backend" => {
                backend = match iter.next().ok_or("--backend needs a value")?.as_str() {
                    "appcontainer" => Backend::AppContainer,
                    "user" => Backend::User,
                    other => return Err(format!("unknown backend {other}")),
                }
            }
            "--net" => net = true,
            "--" => {
                command = Some(iter.by_ref().cloned().collect::<Vec<String>>());
                break;
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Scan {
        backend,
        command,
        denies,
        grants,
        host,
        managed,
        member_of,
        name,
        net,
    })
}

fn host_config(scan: Scan, mode: Mode) -> Result<Config, String> {
    if scan.backend != Backend::User {
        return Err("host denies need --backend user".to_owned());
    }
    if scan.managed.is_some()
        || scan.member_of.is_some()
        || scan.command.is_some()
        || scan.name.is_some()
        || scan.net
        || !scan.grants.is_empty()
    {
        return Err("host denies take only --deny".to_owned());
    }
    Ok(Config {
        backend: scan.backend,
        command: Vec::new(),
        denies: scan.denies,
        grants: scan.grants,
        group: Some(HOST_GROUP.to_owned()),
        mode,
        name: String::new(),
        net: scan.net,
    })
}

fn managed_config(scan: Scan, mode: Mode, group: String) -> Result<Config, String> {
    if scan.backend != Backend::User {
        return Err("group setup and teardown need --backend user".to_owned());
    }
    if scan.member_of.is_some() || scan.command.is_some() || scan.name.is_some() || scan.net {
        return Err("group setup and teardown take only --grant and --deny".to_owned());
    }
    if !valid_name(&group) {
        return Err(format!("invalid group name {group:?}"));
    }
    Ok(Config {
        backend: scan.backend,
        command: Vec::new(),
        denies: scan.denies,
        grants: scan.grants,
        group: Some(group),
        mode,
        name: String::new(),
        net: scan.net,
    })
}

fn run_config(scan: Scan) -> Result<Config, String> {
    let command = scan.command.ok_or("missing -- before the command")?;
    if command.is_empty() {
        return Err("no command after --".to_owned());
    }
    let name = scan.name.ok_or("--name is required")?;
    if !valid_name(&name) {
        return Err(format!("invalid container name {name:?}"));
    }
    if let Some(group) = scan.member_of.as_ref() {
        if scan.backend != Backend::User {
            return Err("--group needs --backend user".to_owned());
        }
        if !valid_name(group) {
            return Err(format!("invalid group name {group:?}"));
        }
    }
    Ok(Config {
        backend: scan.backend,
        command,
        denies: scan.denies,
        grants: scan.grants,
        group: scan.member_of,
        mode: Mode::Run,
        name,
        net: scan.net,
    })
}

pub(crate) fn parse(args: &[String]) -> Result<Config, String> {
    let mut scan = scan_args(args)?;
    if let Some(mode) = scan.host {
        return host_config(scan, mode);
    }
    if let Some((mode, group)) = scan.managed.take() {
        return managed_config(scan, mode, group);
    }
    run_config(scan)
}

pub(crate) fn ancestors(grants: &[String]) -> Result<Vec<String>, String> {
    let mut granted = Vec::new();
    for grant in grants {
        let path = grant.replace('/', "\\");
        let parts: Vec<&str> = path.split('\\').filter(|part| !part.is_empty()).collect();
        let drive = parts.first().map_or(&b""[..], |part| part.as_bytes());
        if path.starts_with('\\')
            || !matches!(*drive, [letter, b':'] if letter.is_ascii_alphabetic())
        {
            return Err(format!("grant {grant:?} is not a drive letter path"));
        }
        granted.push(parts.join("\\"));
    }
    let covered = |candidate: &str| {
        let dir = candidate.trim_end_matches('\\').to_lowercase();
        granted.iter().any(|grant| {
            let lower = grant.to_lowercase();
            dir == lower || dir.starts_with(&format!("{lower}\\"))
        })
    };
    let mut out: Vec<String> = Vec::new();
    for path in &granted {
        let parts: Vec<&str> = path.split('\\').collect();
        for depth in 1..parts.len() {
            let above = parts.get(..depth).unwrap_or_default();
            let dir = match *above {
                [drive] => format!("{drive}\\"),
                _ => above.join("\\"),
            };
            if !covered(&dir) && !out.iter().any(|have| have.eq_ignore_ascii_case(&dir)) {
                out.push(dir);
            }
        }
    }
    Ok(out)
}

pub(crate) fn acl_waves(paths: &[&str]) -> Vec<Vec<usize>> {
    let norm: Vec<String> = paths
        .iter()
        .map(|path| {
            path.replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase()
        })
        .collect();
    let nested = |left: &str, right: &str| {
        left == right
            || left.starts_with(&format!("{right}\\"))
            || right.starts_with(&format!("{left}\\"))
    };
    let mut wave_of: Vec<usize> = Vec::new();
    let mut waves: Vec<Vec<usize>> = Vec::new();
    for (at, path) in norm.iter().enumerate() {
        let wave = norm
            .iter()
            .zip(&wave_of)
            .filter(|pair| nested(path, pair.0))
            .map(|(_, depth)| depth + 1)
            .max()
            .unwrap_or(0);
        wave_of.push(wave);
        match waves.get_mut(wave) {
            Some(members) => members.push(at),
            None => waves.push(vec![at]),
        }
    }
    waves
}

pub(crate) fn path_key(path: &str) -> String {
    let normalized = path.replace('/', "\\");
    dx_path::without_verbatim_str(&normalized)
        .trim_end_matches('\\')
        .to_lowercase()
}

fn group_owner(name: &str) -> Option<(u32, &str)> {
    let rest = name.strip_prefix("dxh-")?;
    let split = rest.find('-').unwrap_or(rest.len());
    let (digits, scope) = rest.split_at(split);
    if digits.is_empty() || digits.len() > 10 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((digits.parse().ok()?, scope))
}

pub(crate) fn stale_groups(
    names: &[String],
    own: &str,
    alive: impl Fn(u32) -> bool,
) -> Vec<String> {
    let own_scope = group_owner(own).map_or("", |(_, scope)| scope);
    names
        .iter()
        .filter(|name| name.as_str() != own)
        .filter(|name| {
            group_owner(name).is_some_and(|(pid, scope)| scope == own_scope && !alive(pid))
        })
        .cloned()
        .collect()
}

pub(crate) fn password(bytes: &[u8]) -> String {
    const CLASSES: [&str; 4] = [
        "ABCDEFGHJKLMNPQRSTUVWXYZ",
        "abcdefghijkmnpqrstuvwxyz",
        "23456789",
        "!#$%&*+-=?@^_",
    ];
    bytes
        .iter()
        .zip(CLASSES.iter().cycle())
        .filter_map(|(byte, class)| class.chars().nth(usize::from(*byte) % class.len()))
        .collect()
}

pub(crate) fn command_line(command: &[String]) -> String {
    command
        .iter()
        .map(|arg| quote(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn logon_command_line(command: &[String]) -> Result<String, String> {
    let line = command_line(command);
    if line.encode_utf16().count() > 1024 {
        return Err(format!(
            "the command line of {} is longer than the 1024 characters the run account accepts",
            command.first().map_or("", String::as_str)
        ));
    }
    Ok(line)
}

fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for ch in arg.chars() {
        match ch {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                out.push(ch);
                slashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

pub(crate) const ESSENTIAL: [&str; 11] = [
    "SystemRoot",
    "windir",
    "SystemDrive",
    "ComSpec",
    "PATHEXT",
    "USERPROFILE",
    "LOCALAPPDATA",
    "APPDATA",
    "ProgramData",
    "TEMP",
    "TMP",
];

pub(crate) fn environment(
    parent: &[(String, String)],
    defaults: &[(String, String)],
) -> (Vec<u16>, Vec<String>) {
    let mut vars: Vec<(String, String)> = parent.to_vec();
    let mut added = Vec::new();
    for name in ESSENTIAL {
        if vars.iter().any(|pair| pair.0.eq_ignore_ascii_case(name)) {
            continue;
        }
        if let Some(pair) = defaults
            .iter()
            .find(|pair| pair.0.eq_ignore_ascii_case(name))
        {
            vars.push((name.to_owned(), pair.1.clone()));
            added.push(name.to_owned());
        }
    }
    vars.sort_by_key(|pair| pair.0.to_uppercase());
    let mut block = Vec::new();
    for (name, value) in vars {
        block.extend(format!("{name}={value}").encode_utf16());
        block.push(0);
    }
    block.push(0);
    (block, added)
}

pub(crate) fn run_account(name: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("dxh-{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn parses_flags_grants_and_command() {
        let config = parse(&strings(&[
            "--name", "run-1", "--net", "--grant", "C:\\a b", "--grant", "C:\\c", "--", "cmd.exe",
            "/c", "--net",
        ]))
        .unwrap();
        assert_eq!(config.name, "run-1");
        assert!(config.net);
        assert_eq!(config.grants, ["C:\\a b", "C:\\c"]);
        assert_eq!(config.command, ["cmd.exe", "/c", "--net"]);
    }

    #[test]
    fn backend_and_deny_are_parsed() {
        let config = parse(&strings(&[
            "--name",
            "n",
            "--backend",
            "user",
            "--deny",
            "C:\\x",
            "--",
            "y",
        ]))
        .unwrap();
        assert_eq!(config.backend, Backend::User);
        assert_eq!(config.denies, ["C:\\x"]);
        let default = parse(&strings(&["--name", "n", "--", "y"])).unwrap();
        assert_eq!(default.backend, Backend::AppContainer);
        drop(parse(&strings(&["--name", "n", "--backend", "x", "--", "y"])).unwrap_err());
    }

    #[test]
    fn a_run_can_join_a_group() {
        let config = parse(&strings(&[
            "--name",
            "n",
            "--backend",
            "user",
            "--group",
            "dxh-7",
            "--",
            "y",
        ]))
        .unwrap();
        assert_eq!(config.mode, Mode::Run);
        assert_eq!(config.group.as_deref(), Some("dxh-7"));
        drop(parse(&strings(&["--name", "n", "--group", "dxh-7", "--", "y"])).unwrap_err());
        drop(
            parse(&strings(&[
                "--name",
                "n",
                "--backend",
                "user",
                "--group",
                "a b",
                "--",
                "y",
            ]))
            .unwrap_err(),
        );
    }

    #[test]
    fn group_setup_and_teardown_take_paths_and_no_command() {
        let setup = parse(&strings(&[
            "--backend",
            "user",
            "--setup-group",
            "dxh-7",
            "--grant",
            "C:\\q",
            "--deny",
            "C:\\x",
        ]))
        .unwrap();
        assert_eq!(setup.mode, Mode::SetupGroup);
        assert_eq!(setup.group.as_deref(), Some("dxh-7"));
        assert_eq!(setup.grants, ["C:\\q"]);
        assert_eq!(setup.denies, ["C:\\x"]);
        assert_eq!(setup.command, Vec::<String>::new());
        let teardown = parse(&strings(&[
            "--backend",
            "user",
            "--teardown-group",
            "dxh-7",
            "--grant",
            "C:\\q",
        ]))
        .unwrap();
        assert_eq!(teardown.mode, Mode::TeardownGroup);
    }

    #[test]
    fn group_setup_rejects_other_backends_and_run_flags() {
        for args in [
            vec!["--setup-group", "g"],
            vec!["--backend", "appcontainer", "--teardown-group", "g"],
            vec!["--backend", "user", "--setup-group", "g", "--group", "g"],
            vec!["--backend", "user", "--setup-group", "g", "--", "x"],
            vec!["--backend", "user", "--setup-group", "g", "--name", "n"],
            vec!["--backend", "user", "--setup-group", "g", "--net"],
            vec![
                "--backend",
                "user",
                "--setup-group",
                "g",
                "--teardown-group",
                "g",
            ],
            vec!["--backend", "user", "--setup-group", ""],
        ] {
            assert!(parse(&strings(&args)).is_err(), "{args:?}");
        }
    }

    #[test]
    fn host_denies_take_only_denies() {
        for (flag, mode) in [
            ("--ensure-host-denies", Mode::EnsureHostDenies),
            ("--remove-host-denies", Mode::RemoveHostDenies),
        ] {
            let config = parse(&strings(&["--backend", "user", flag, "--deny", "C:\\x"])).unwrap();
            assert_eq!(config.mode, mode);
            assert_eq!(config.group.as_deref(), Some(HOST_GROUP));
            assert_eq!(config.denies, ["C:\\x"]);
            assert!(config.grants.is_empty() && config.command.is_empty());
        }
        for args in [
            vec!["--ensure-host-denies"],
            vec!["--backend", "appcontainer", "--remove-host-denies"],
            vec![
                "--backend",
                "user",
                "--ensure-host-denies",
                "--grant",
                "C:\\q",
            ],
            vec!["--backend", "user", "--ensure-host-denies", "--group", "g"],
            vec![
                "--backend",
                "user",
                "--ensure-host-denies",
                "--setup-group",
                "g",
            ],
            vec!["--backend", "user", "--ensure-host-denies", "--name", "n"],
            vec!["--backend", "user", "--ensure-host-denies", "--net"],
            vec!["--backend", "user", "--ensure-host-denies", "--", "x"],
            vec![
                "--backend",
                "user",
                "--ensure-host-denies",
                "--remove-host-denies",
            ],
        ] {
            assert!(parse(&strings(&args)).is_err(), "{args:?}");
        }
    }

    #[test]
    fn path_keys_ignore_case_slashes_and_prefixes() {
        let key = path_key(r"C:\Program Files\Microsoft Visual Studio");
        assert_eq!(key, r"c:\program files\microsoft visual studio");
        assert_eq!(
            path_key(r"\\?\c:\PROGRAM FILES\Microsoft Visual Studio\"),
            key
        );
        assert_eq!(path_key("C:/Program Files/Microsoft Visual Studio/"), key);
        assert_eq!(path_key(r"\\?\UNC\Srv\Share\VS\"), r"\\srv\share\vs");
        assert_eq!(path_key("//?/UNC/srv/share/vs"), r"\\srv\share\vs");
        assert_eq!(path_key(r"\\srv\share\vs"), r"\\srv\share\vs");
    }

    #[test]
    fn group_owner_reads_only_run_group_names() {
        assert_eq!(group_owner("dxh-123"), Some((123, "")));
        assert_eq!(group_owner("dxh-4294967295"), Some((u32::MAX, "")));
        assert_eq!(group_owner("dxh-123-test"), Some((123, "-test")));
        assert_eq!(group_owner(&run_account("dx-hermetic-1-0")), None);
        assert_eq!(group_owner("dxh-0123456789abcdef"), None);
        assert_eq!(group_owner("dxh-"), None);
        assert_eq!(group_owner("dxh-+5"), None);
        assert_eq!(group_owner("dxh-99999999999"), None);
        assert_eq!(group_owner("dxh-4294967296"), None);
        assert_eq!(group_owner("Administrators"), None);
    }

    #[test]
    fn stale_groups_keeps_only_dead_pids_and_never_its_own() {
        let names = strings(&[
            "Administrators",
            "dxh-10",
            "dxh-11",
            "dxh-12",
            "dxh-12-test",
            "dxh-0123456789abcdef",
        ]);
        let alive = |pid| pid == 11;
        assert_eq!(stale_groups(&names, "dxh-12", alive), ["dxh-10"]);
        assert_eq!(stale_groups(&names, "dxh-99", alive), ["dxh-10", "dxh-12"]);
        let shared = strings(&[HOST_GROUP, "dxh-10"]);
        assert_eq!(stale_groups(&shared, "dxh-99", |_| false), ["dxh-10"]);
        let scoped = strings(&["dxh-10", "dxh-10-sweep", "dxh-11-sweep", "dxh-12-other"]);
        assert_eq!(
            stale_groups(&scoped, "dxh-99-sweep", |_| false),
            ["dxh-10-sweep", "dxh-11-sweep"]
        );
        assert_eq!(stale_groups(&scoped, "dxh-99", |_| false), ["dxh-10"]);
    }

    #[test]
    fn user_names_fit_the_account_limit_and_differ() {
        let one = run_account("dx-hermetic-1-0");
        assert_eq!(one.len(), 20);
        assert!(one.starts_with("dxh-"));
        assert_ne!(one, run_account("dx-hermetic-1-1"));
        assert_eq!(one, run_account("dx-hermetic-1-0"));
    }

    #[test]
    fn passwords_have_every_character_class() {
        let word = password(&[7; 24]);
        assert_eq!(word.len(), 24);
        assert!(word.chars().any(|ch| ch.is_ascii_uppercase()));
        assert!(word.chars().any(|ch| ch.is_ascii_lowercase()));
        assert!(word.chars().any(|ch| ch.is_ascii_digit()));
        assert!(word.chars().any(|ch| !ch.is_ascii_alphanumeric()));
    }

    #[test]
    fn network_is_denied_by_default() {
        assert!(!parse(&strings(&["--name", "n", "--", "x"])).unwrap().net);
    }

    #[test]
    fn rejects_bad_command_lines() {
        for args in [
            vec!["--", "x"],
            vec!["--name", "n"],
            vec!["--name", "n", "--"],
            vec!["--name", "bad name", "--", "x"],
            vec!["--name", "n", "--grant"],
            vec!["--name", "n", "--bogus", "--", "x"],
        ] {
            assert!(parse(&strings(&args)).is_err(), "{args:?}");
        }
    }

    #[test]
    fn logon_command_line_stops_at_1024_characters() {
        let fits = strings(&["bazel.exe", &"a".repeat(1014)]);
        assert_eq!(logon_command_line(&fits).unwrap().len(), 1024);
        let long = strings(&["bazel.exe", &"a".repeat(1015)]);
        let err = logon_command_line(&long).unwrap_err();
        assert!(err.contains("bazel.exe"), "{err}");
    }

    #[test]
    fn quotes_for_the_windows_command_line() {
        let line = command_line(&strings(&["a", "b c", "", "d\"e", "f g\\"]));
        assert_eq!(line, "a \"b c\" \"\" \"d\\\"e\" \"f g\\\\\"");
    }

    fn pairs(vars: &[(&str, &str)]) -> Vec<(String, String)> {
        vars.iter()
            .map(|&(first, second)| (first.to_owned(), second.to_owned()))
            .collect()
    }

    fn decode(block: &[u16]) -> Vec<String> {
        block
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }

    #[test]
    fn parent_value_wins_over_default() {
        let (block, added) = environment(
            &pairs(&[("temp", "C:\\mine")]),
            &pairs(&[("TEMP", "C:\\other")]),
        );
        assert_eq!(decode(&block), ["temp=C:\\mine"]);
        assert_eq!(added, Vec::<String>::new());
    }

    #[test]
    fn missing_names_are_added_and_others_dropped() {
        let (block, added) = environment(
            &pairs(&[("FOO", "1")]),
            &pairs(&[("LOCALAPPDATA", "C:\\l"), ("ProgramFiles", "C:\\p")]),
        );
        assert_eq!(decode(&block), ["FOO=1", "LOCALAPPDATA=C:\\l"]);
        assert_eq!(added, ["LOCALAPPDATA"]);
    }

    #[test]
    fn sort_ignores_case_and_block_ends_in_two_nuls() {
        let (block, _) = environment(&pairs(&[("b", "1"), ("A", "2"), ("c", "3")]), &[]);
        assert_eq!(decode(&block), ["A=2", "b=1", "c=3"]);
        assert_eq!(block[block.len() - 2..], [0, 0]);
    }

    #[test]
    fn ancestors_run_from_the_drive_root_down() {
        let dirs = ancestors(&strings(&["D:\\a\\b c\\d"])).unwrap();
        assert_eq!(dirs, ["D:\\", "D:\\a", "D:\\a\\b c"]);
    }

    #[test]
    fn ancestors_of_two_grants_are_merged() {
        let dirs = ancestors(&strings(&["D:\\a\\b", "d:\\A\\c\\", "E:/x/"])).unwrap();
        assert_eq!(dirs, ["D:\\", "D:\\a", "E:\\"]);
    }

    #[test]
    fn ancestors_skip_granted_directories() {
        let dirs = ancestors(&strings(&["D:\\a", "D:\\a\\b\\c", "d:\\A\\B"])).unwrap();
        assert_eq!(dirs, ["D:\\"]);
        assert_eq!(
            ancestors(&strings(&["D:\\"])).unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn ancestors_reject_unc_paths() {
        drop(ancestors(&strings(&["\\\\server\\share\\x"])).unwrap_err());
        drop(ancestors(&strings(&["relative\\x"])).unwrap_err());
        drop(ancestors(&strings(&["D:x"])).unwrap_err());
    }

    #[test]
    fn disjoint_acl_paths_form_one_wave() {
        let waves = acl_waves(&[
            "D:\\q",
            "C:\\Program Files\\LLVM",
            "C:\\Program Files (x86)\\Windows Kits",
        ]);
        assert_eq!(waves, [vec![0, 1, 2]]);
    }

    #[test]
    fn a_parent_then_its_child_form_two_waves() {
        let waves = acl_waves(&["D:\\a", "C:\\x", "D:\\a\\b", "D:\\a\\b\\c", "D:\\z"]);
        assert_eq!(waves, [vec![0, 1, 4], vec![2], vec![3]]);
    }

    #[test]
    fn acl_waves_ignore_case_and_slashes() {
        assert_eq!(
            acl_waves(&["C:/Program Files/", "c:\\PROGRAM FILES\\x"]),
            [vec![0], vec![1]]
        );
        assert_eq!(acl_waves(&["D:\\a", "d:/A"]), [vec![0], vec![1]]);
    }

    #[test]
    fn acl_waves_do_not_nest_on_a_shared_prefix() {
        assert_eq!(acl_waves(&["C:\\a", "C:\\ab"]), [vec![0, 1]]);
    }
}
