mod known_source;

use dx_symbols::{CliError, SymbolsError};
use dx_testing::{env_file, must};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn entry(var: &str, suffix: &str) -> PathBuf {
    dx_testing::env_file_ending(var, suffix)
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
    let scratch = dx_test_scratch::tempdir("pdb-symbolize");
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
    known_source::assert_line_in_known_function(line);
}

#[test]
fn manifest_matches_the_binary_and_its_pdb() {
    let binary = env_file("DX_KNOWN_BINARY");
    let pe = dx_symbols::pe_codeview(&dx_testing::read_bytes(&binary)).unwrap();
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
    let pe =
        dx_symbols::pe_codeview(&dx_testing::read_bytes(&env_file("DX_KNOWN_BINARY"))).unwrap();
    assert!(
        !pe.path.contains('/') && !pe.path.contains('\\'),
        "{}",
        pe.path
    );
}

fn failure_without_a_manifest(name: &str, pdb: Option<&Path>) -> CliError {
    let scratch = must(dx_test_scratch::scratch(name), name);
    let tmp = scratch.path();
    let manifest = tmp.join("manifest.json");
    let binary = env_file("DX_KNOWN_BINARY");
    let mut args = vec![
        "symbols_pdb",
        "--in",
        str_of(&binary),
        "--manifest",
        str_of(&manifest),
    ];
    if let Some(pdb) = pdb {
        args.extend(["--pdb", str_of(pdb)]);
    }
    let args: Vec<String> = args.into_iter().map(str::to_owned).collect();
    let error = dx_symbols::entry::try_pdb(&args).unwrap_err();
    assert!(!manifest.exists());
    error
}

#[test]
fn pdb_of_another_binary_fails() {
    let error = failure_without_a_manifest("pdb-other", Some(&other_pdb()));
    assert!(
        matches!(error, CliError::Symbols(SymbolsError::GuidMismatch { .. })),
        "{error:?}"
    );
}

#[test]
fn truncated_pdb_fails() {
    let scratch = dx_test_scratch::tempdir("pdb-truncated");
    let tmp = scratch.path();
    let bytes = dx_testing::read_bytes(&known_pdb());
    let short = tmp.join("short.pdb");
    std::fs::write(&short, &bytes[..bytes.len() / 2]).unwrap();
    let error = failure_without_a_manifest("pdb-truncated-run", Some(&short));
    assert!(matches!(error, CliError::Symbols(_)), "{error:?}");
}

#[test]
fn missing_pdb_flag_fails() {
    let error = failure_without_a_manifest("pdb-missing", None);
    assert!(matches!(error, CliError::MissingFlag("--pdb")), "{error:?}");
}
