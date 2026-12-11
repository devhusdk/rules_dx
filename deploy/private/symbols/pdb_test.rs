use dx_testing::{env_file, must};
use std::fmt::Write as _;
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

fn known_pdb() -> PathBuf {
    entry("DX_KNOWN_PDB_SYMBOLS", ".pdb")
}

fn known_manifest() -> PathBuf {
    entry("DX_KNOWN_PDB_SYMBOLS", ".pdb.json")
}

fn other_pdb() -> PathBuf {
    entry("DX_OTHER_PDB_SYMBOLS", ".pdb")
}

fn str_of(path: &Path) -> &str {
    must(path.to_str().ok_or(path), "path is not UTF-8")
}

#[test]
fn symbolizes_known_function_from_the_pdb() {
    let scratch = dx_test_scratch::scratch("pdb-symbolize").unwrap();
    let tmp = scratch.path();
    let exe = tmp.join("known.exe");
    let pdb = tmp.join("known.pdb");
    let _unused_exe = std::fs::copy(env_file("DX_KNOWN_BINARY"), &exe).unwrap();
    let _unused_pdb = std::fs::copy(known_pdb(), &pdb).unwrap();
    let run = dx_testing::run(&exe, &[], &[]).unwrap();
    let rva: i64 = run.stdout.lines().nth(1).unwrap().trim().parse().unwrap();
    let obj = format!("--obj={}", exe.display());
    let pdb_arg = format!("--pdb={}", pdb.display());
    let address = format!("0x{rva:x}");
    let sym = dx_testing::run(
        &env_file("DX_LLVM_SYMBOLIZER"),
        &[
            obj.as_str(),
            pdb_arg.as_str(),
            "--relative-address",
            address.as_str(),
        ],
        &[],
    )
    .unwrap();
    assert!(sym.status.success(), "{}", sym.stderr);
    let lines: Vec<&str> = sym.stdout.lines().collect();
    assert_eq!(lines[0], "dx_known_function", "{}", sym.stdout);
    let parts: Vec<&str> = lines[1].split(':').collect();
    assert!(parts.len() >= 3, "{}", lines[1]);
    let file = parts[parts.len() - 3];
    let line: usize = parts[parts.len() - 2].parse().unwrap();
    assert!(file.ends_with("known.c"), "{file}");
    let source = String::from_utf8(read(&env_file("DX_KNOWN_SOURCE"))).unwrap();
    let text = source.lines().nth(line - 1).unwrap_or("");
    assert!(
        text.contains("dx_known_function") || text.contains("x * 7"),
        "line {line} is {text:?}"
    );
}

#[test]
fn manifest_matches_the_binary_and_its_pdb() {
    let binary = env_file("DX_KNOWN_BINARY");
    let pe = dx_symbols::pe_codeview(&read(&binary)).unwrap();
    let json = dx_testing::read_json(&known_manifest()).unwrap();
    let guid = pe.guid.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").unwrap_or_default();
        hex
    });
    assert_eq!(json["guid"], guid);
    assert_eq!(json["age"], pe.age);
    assert_eq!(
        json["sha256"].as_str().unwrap(),
        dx_testing::sha256_file(&binary).unwrap()
    );
}

#[test]
fn codeview_path_is_a_bare_file_name() {
    let pe = dx_symbols::pe_codeview(&read(&env_file("DX_KNOWN_BINARY"))).unwrap();
    assert!(
        !pe.path.contains('/') && !pe.path.contains('\\'),
        "{}",
        pe.path
    );
}

fn fails_and_writes_nothing(name: &str, pdb: Option<&Path>) {
    let scratch = must(dx_test_scratch::scratch(name), name);
    let tmp = scratch.path();
    let manifest = tmp.join("manifest.json");
    let binary = env_file("DX_KNOWN_BINARY");
    let mut args = vec!["--in", str_of(&binary), "--manifest", str_of(&manifest)];
    if let Some(pdb) = pdb {
        args.extend(["--pdb", str_of(pdb)]);
    }
    let run = run_dx("symbols_pdb", &args);
    assert!(!run.status.success(), "{}", run.stdout);
    assert!(!manifest.exists());
}

#[test]
fn pdb_of_another_binary_fails() {
    fails_and_writes_nothing("pdb-other", Some(&other_pdb()));
}

#[test]
fn truncated_pdb_fails() {
    let scratch = dx_test_scratch::scratch("pdb-truncated").unwrap();
    let tmp = scratch.path();
    let bytes = read(&known_pdb());
    let short = tmp.join("short.pdb");
    std::fs::write(&short, &bytes[..bytes.len() / 2]).unwrap();
    fails_and_writes_nothing("pdb-truncated-run", Some(&short));
}

#[test]
fn missing_pdb_flag_fails() {
    fails_and_writes_nothing("pdb-missing", None);
}
