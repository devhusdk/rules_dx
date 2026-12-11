use dx_testing::{env_file, must};
use std::path::{Path, PathBuf};

fn run_dx(subcommand: &str, args: &[&str]) -> dx_testing::Run {
    let full: Vec<&str> = core::iter::once(subcommand)
        .chain(args.iter().copied())
        .collect();
    must(dx_testing::run(&env_file("DX"), &full, &[]), subcommand)
}

fn read(path: &Path) -> Vec<u8> {
    must(std::fs::read(path), &path.display().to_string())
}

fn entry(var: &str, suffix: &str) -> PathBuf {
    let list = must(std::env::var(var), &format!("{var} must list the symbols"));
    let rel = must(
        list.split_whitespace()
            .find(|item| item.ends_with(suffix))
            .ok_or(suffix),
        &format!("{var} has no {suffix}"),
    );
    dx_testing::resolve_runfiles(rel)
}

fn known_bundle() -> PathBuf {
    entry("DX_KNOWN_DSYM_SYMBOLS", ".dSYM")
}

fn known_manifest() -> PathBuf {
    entry("DX_KNOWN_DSYM_SYMBOLS", ".dsym.json")
}

#[test]
fn symbolizes_known_function_from_the_dsym_alone() {
    let dwarf = dx_symbols::dwarf_file(&known_bundle()).expect("one DWARF file in the dSYM");
    let nm = dx_testing::run(&env_file("DX_LLVM_NM"), &[dwarf.to_str().unwrap()], &[]).unwrap();
    let addr = nm
        .stdout
        .lines()
        .find_map(|line| {
            let mut words = line.split_whitespace();
            let addr = words.next()?;
            words
                .any(|token| token.trim_start_matches('_') == "dx_known_function")
                .then(|| addr.to_owned())
        })
        .expect("dx_known_function in the dSYM");
    let obj = format!("--obj={}", dwarf.display());
    let address = format!("0x{addr}");
    let sym = dx_testing::run(
        &env_file("DX_LLVM_SYMBOLIZER"),
        &[obj.as_str(), address.as_str()],
        &[],
    )
    .unwrap();
    assert!(sym.status.success(), "{}", sym.stderr);
    let lines: Vec<&str> = sym.stdout.lines().collect();
    assert_eq!(lines[0].trim_start_matches('_'), "dx_known_function");
    let parts: Vec<&str> = lines[1].split(':').collect();
    assert!(parts.len() >= 3, "{}", lines[1]);
    let file = parts[parts.len() - 3];
    let line: usize = parts[parts.len() - 2].parse().unwrap();
    assert!(
        file.ends_with("known.c") && !file.starts_with('/'),
        "{file}"
    );
    assert!(line > 0, "{}", sym.stdout);
    let source = String::from_utf8(read(&env_file("DX_KNOWN_SOURCE"))).unwrap();
    let source_lines: Vec<&str> = source.lines().collect();
    let start = source_lines
        .iter()
        .position(|text| text.contains("dx_known_function(int value)"))
        .expect("dx_known_function in known.c");
    let end = source_lines
        .iter()
        .skip(start)
        .position(|text| *text == "}")
        .expect("end of dx_known_function")
        .saturating_add(start);
    assert!(
        (start..=end).contains(&(line - 1)),
        "line {line} is {:?}, outside dx_known_function",
        source_lines.get(line - 1)
    );
}

#[test]
fn manifest_matches_the_binary_and_its_dsym() {
    let binary = env_file("DX_KNOWN_BINARY");
    let dwarf = dx_symbols::dwarf_file(&known_bundle()).unwrap();
    let pair = dx_symbols::check_dsym(&read(&binary), &read(&dwarf)).unwrap();
    let json = dx_testing::read_json(&known_manifest()).unwrap();
    assert_eq!(json["uuid"], pair.uuid);
    assert_eq!(json["arch"], pair.arch);
    assert!(
        json["dwarf"]
            .as_str()
            .unwrap()
            .starts_with("Contents/Resources/DWARF/")
    );
    assert_ne!(json["dsymutil"].as_str().unwrap_or(""), "");
    assert_eq!(
        json["sha256"].as_str().unwrap(),
        dx_testing::sha256_file(&binary).unwrap()
    );
}

#[test]
fn missing_dsym_fails_and_writes_nothing() {
    let scratch = dx_test_scratch::scratch("dsym-missing").unwrap();
    let tmp = scratch.path();
    let manifest = tmp.join("manifest.json");
    let missing = tmp.join("missing.dSYM");
    let dsymutil = env_file("DX_DSYMUTIL");
    let binary = env_file("DX_KNOWN_BINARY");
    let args = [
        "--dsymutil",
        dsymutil.to_str().unwrap(),
        "--in",
        binary.to_str().unwrap(),
        "--bundle",
        missing.to_str().unwrap(),
        "--manifest",
        manifest.to_str().unwrap(),
    ];
    let run = run_dx("symbols_dsym", &args);
    assert!(!run.status.success());
    assert!(run.stderr.contains("cannot read dSYM"), "{}", run.stderr);
    assert!(!manifest.exists());
}
