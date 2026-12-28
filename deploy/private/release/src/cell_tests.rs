use super::*;
use core::cell::RefCell;
use core::error::Error as _;
use core::slice;
use dx_module_bazel::ModuleFile;
use dx_testing::cli::strings;

const EM_X86_64: u16 = 62;
const EM_AARCH64: u16 = 183;

const SNIPPET: &str =
    "module(name = \"my_project\")\n\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";

const TAR: &str = "dx-linux-x86_64-tar-gz.json";

const FIXTURE_LICENSE: &str = "fixture-license";

struct FakeRunner {
    calls: RefCell<Vec<String>>,
    fail: Vec<&'static str>,
    fail_stdout: &'static str,
    snippet: Option<&'static str>,
    version: String,
}

impl FakeRunner {
    fn new() -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            fail: Vec::new(),
            fail_stdout: "",
            snippet: Some(SNIPPET),
            version: "dx 1.2.3\n".to_owned(),
        }
    }
}

impl Runner for FakeRunner {
    fn run(&self, program: &Path, args: &[&str], cwd: &Path) -> RunOutput {
        let dir = file_name(cwd);
        self.calls.borrow_mut().push(format!(
            "{} {} in {dir}",
            file_name(program),
            args.join(" ")
        ));
        if self.fail.contains(&args[0]) {
            return RunOutput::new(
                false,
                self.fail_stdout.to_owned(),
                format!("{} broke\n", args[0]),
            );
        }
        if args[0] == "init"
            && let Some(snippet) = self.snippet
        {
            fs::write(cwd.join("MODULE.bazel"), snippet).expect("module");
        }
        let stdout = if args[0] == "--version" {
            self.version.clone()
        } else {
            "ok\n".to_owned()
        };
        RunOutput::new(true, stdout, String::new())
    }
}

type Members = Vec<(String, Vec<u8>, u32)>;

struct Fixture {
    _dir: dx_test_scratch::TempDir,
    inputs: QualifyInputs,
}

pub(crate) struct Release {
    pub dir: dx_test_scratch::TempDir,
    pub expected: Expected,
    pub matrix: Vec<Cell>,
}

impl Release {
    pub(crate) fn archives(&self) -> PathBuf {
        self.dir.path().join("archives")
    }

    pub(crate) fn edit(&self, name: &str, edit: impl FnOnce(&mut serde_json::Value)) {
        let path = self.records().join(name);
        let mut value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
        edit(&mut value);
        fs::write(&path, value.to_string()).expect("write");
    }

    fn errors(&self) -> Vec<String> {
        self.verify().expect_err("must fail")
    }

    pub(crate) fn records(&self) -> PathBuf {
        self.dir.path().join("records")
    }

    fn verify(&self) -> Result<Vec<CellRecord>, Vec<String>> {
        verify(
            &self.matrix,
            &self.records(),
            &self.archives(),
            &self.expected,
        )
    }
}

fn wide(len: usize) -> u64 {
    u64::try_from(len).expect("u64")
}

fn le<T>(value: T) -> Vec<u8>
where
    T: Into<u64>,
{
    let mut remaining: u64 = value.into();
    iter::repeat_with(|| {
        let byte = u8::try_from(remaining & 0xff).expect("byte");
        remaining >>= 8u32;
        byte
    })
    .take(size_of::<T>())
    .collect()
}

fn be<T>(value: T) -> Vec<u8>
where
    T: Into<u64>,
{
    let mut bytes = le(value);
    bytes.reverse();
    bytes
}

fn le32_at(bytes: &[u8], at: usize) -> u32 {
    let end = at.saturating_add(4);
    bytes[at..end]
        .iter()
        .rev()
        .fold(0u32, |acc, byte| (acc << 8u32) | u32::from(*byte))
}

fn put(image: &mut Vec<u8>, at: usize, bytes: &[u8]) {
    let end = at.saturating_add(bytes.len());
    if image.len() < end {
        image.resize(end, 0);
    }
    image[at..end].copy_from_slice(bytes);
}

fn elf(machine: u16, needed: &[&str]) -> Vec<u8> {
    let mut image = vec![0u8; 64];
    put(&mut image, 0, &[0x7f, b'E', b'L', b'F', 2, 1, 1, 0]);
    put(&mut image, 16, &le(2u16));
    put(&mut image, 18, &le(machine));
    put(&mut image, 20, &le(1u32));
    put(&mut image, 52, &le(64u16));
    put(&mut image, 54, &le(56u16));
    put(&mut image, 58, &le(64u16));
    let mut strings = vec![0u8];
    let mut offsets = Vec::new();
    for name in needed {
        offsets.push(wide(strings.len()));
        strings.extend_from_slice(name.as_bytes());
        strings.push(0);
    }
    let strings_at = 256usize;
    let dynamic_at = strings_at
        .saturating_add(strings.len())
        .div_ceil(8)
        .saturating_mul(8);
    put(&mut image, strings_at, &strings);
    let mut dynamic = Vec::new();
    for offset in &offsets {
        dynamic.extend_from_slice(&le(1u64));
        dynamic.extend_from_slice(&le(*offset));
    }
    for (tag, value) in [(5u64, wide(strings_at)), (10, wide(strings.len()))] {
        dynamic.extend_from_slice(&le(tag));
        dynamic.extend_from_slice(&le(value));
    }
    dynamic.extend_from_slice(&[0u8; 16]);
    put(&mut image, dynamic_at, &dynamic);
    let file_end = wide(dynamic_at.saturating_add(dynamic.len()));
    put(&mut image, 32, &le(64u64));
    put(&mut image, 56, &le(2u16));
    for (index, (kind, at, size)) in [
        (1u32, 0u64, file_end),
        (2, wide(dynamic_at), wide(dynamic.len())),
    ]
    .into_iter()
    .enumerate()
    {
        let base = 64usize.saturating_add(index.saturating_mul(56));
        put(&mut image, base, &le(kind));
        put(&mut image, base.saturating_add(8), &le(at));
        put(&mut image, base.saturating_add(16), &le(at));
        put(&mut image, base.saturating_add(32), &le(size));
        put(&mut image, base.saturating_add(40), &le(size));
    }
    let headers_at = dynamic_at
        .saturating_add(dynamic.len())
        .div_ceil(8)
        .saturating_mul(8);
    let sections = [
        (0u32, 0usize, 0usize, 0u32, 0u64),
        (3, strings_at, strings.len(), 0, 0),
        (6, dynamic_at, dynamic.len(), 1, 16),
    ];
    for (index, (kind, at, size, link, entsize)) in sections.into_iter().enumerate() {
        let base = headers_at.saturating_add(index.saturating_mul(64));
        put(&mut image, base.saturating_add(4), &le(kind));
        put(&mut image, base.saturating_add(24), &le(wide(at)));
        put(&mut image, base.saturating_add(32), &le(wide(size)));
        put(&mut image, base.saturating_add(40), &le(link));
        put(&mut image, base.saturating_add(48), &le(8u64));
        put(&mut image, base.saturating_add(56), &le(entsize));
    }
    put(&mut image, 40, &le(wide(headers_at)));
    put(&mut image, 60, &le(3u16));
    put(&mut image, 62, &le(1u16));
    image
}

fn macho(cputype: u32) -> Vec<u8> {
    let mut image = Vec::new();
    for word in [
        0xfeed_facfu32,
        cputype,
        0,
        2,
        1,
        24,
        0,
        0,
        0x32,
        24,
        1,
        0x000b_0000,
        0x000b_0000,
        0,
    ] {
        image.extend_from_slice(&le(word));
    }
    image
}

fn fat(slices: &[Vec<u8>]) -> Vec<u8> {
    let mut image = Vec::new();
    image.extend_from_slice(&be(0xcafe_babeu32));
    image.extend_from_slice(&be(u32::try_from(slices.len()).expect("slices")));
    for (index, slice) in slices.iter().enumerate() {
        let cputype = le32_at(slice, 4);
        for word in [
            cputype,
            0,
            4096u32.saturating_mul(u32::try_from(index).expect("index").saturating_add(1)),
            u32::try_from(slice.len()).expect("len"),
            12,
        ] {
            image.extend_from_slice(&be(word));
        }
    }
    for (index, slice) in slices.iter().enumerate() {
        put(
            &mut image,
            4096usize.saturating_mul(index.saturating_add(1)),
            slice,
        );
    }
    image
}

fn pe_head(machine: u16) -> Vec<u8> {
    let mut image = vec![0u8; 0x80];
    put(&mut image, 0, b"MZ");
    put(&mut image, 0x3c, &le(0x40u32));
    put(&mut image, 0x40, b"PE\0\0");
    put(&mut image, 0x44, &le(machine));
    image
}

fn patch_machine(bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let to_arm = dx_binfmt::machine(bytes).expect("machine") == "x86_64";
    if bytes.starts_with(b"\x7fELF") {
        let raw = if to_arm { EM_AARCH64 } else { EM_X86_64 };
        put(&mut out, 18, &le(raw));
    } else if bytes.starts_with(b"MZ") {
        let at = usize::try_from(le32_at(bytes, 0x3c)).expect("offset");
        let raw: u16 = if to_arm { 0xaa64 } else { 0x8664 };
        put(&mut out, at.saturating_add(4), &le(raw));
    } else {
        let raw: u32 = if to_arm { 0x0100_000c } else { 0x0100_0007 };
        put(&mut out, 4, &le(raw));
    }
    out
}

#[test]
fn patch_machine_flips_every_container() {
    for (image, from) in [
        (elf(EM_X86_64, &[]), "x86_64"),
        (elf(EM_AARCH64, &[]), "aarch64"),
        (pe_head(0x8664), "x86_64"),
        (pe_head(0xaa64), "aarch64"),
        (macho(0x0100_0007), "x86_64"),
        (macho(0x0100_000c), "aarch64"),
    ] {
        assert_eq!(dx_binfmt::machine(&image).as_deref(), Some(from));
        let flipped = dx_binfmt::machine(&patch_machine(&image)).expect("flipped");
        assert_ne!(flipped, from);
        assert!(MACHINES.contains(&flipped.as_str()), "{flipped}");
    }
}

fn synthetic_cell(format: &str) -> Cell {
    Cell {
        name: "dx-linux-x86_64".to_owned(),
        os: "linux".to_owned(),
        arch: "x86_64".to_owned(),
        machine: "x86_64".to_owned(),
        format: format.to_owned(),
        exe: "dx".to_owned(),
        runtime: vec!["libextra.so.1".to_owned()],
        notices: Vec::new(),
    }
}

fn synthetic_exe() -> Vec<u8> {
    elf(EM_X86_64, &["libc.so.6", "libm.so.6", "libextra.so.1"])
}

fn host_cell(format: &str) -> (Cell, Vec<u8>) {
    let exe = dx_testing::env_rlocation("DX_RELEASE_HOST_EXE");
    let bytes = fs::read(exe).expect("read exe");
    let images = dx_binfmt::inspect(&bytes).expect("inspect");
    let image = &images[0];
    let os = [("elf", "linux"), ("macho", "macos"), ("pe", "windows")]
        .into_iter()
        .find(|&(kind, _)| kind == image.format.name())
        .map(|(_, os)| os)
        .expect("os");
    let runtime = image
        .needed
        .iter()
        .filter(|needed| !import_allowed(os, needed, &[]))
        .map(|needed| needed.rsplit('/').next().unwrap_or_default().to_owned())
        .collect();
    let exe_name = if os == "windows" { "dx.exe" } else { "dx" };
    let cell = Cell {
        name: format!("dx-{os}-{}", image.machine),
        os: os.to_owned(),
        arch: image.machine.replace("aarch64", "arm64"),
        machine: image.machine.clone(),
        format: format.to_owned(),
        exe: exe_name.to_owned(),
        runtime,
        notices: Vec::new(),
    };
    (cell, bytes)
}

fn identity(cell: &Cell) -> Vec<u8> {
    format!(
        "name: {}\narch: {}\nos: {}\nlinkage: static\nmin_runtime: any\n",
        cell.name, cell.machine, cell.os
    )
    .into_bytes()
}

fn members_of(cell: &Cell, exe: Vec<u8>) -> Members {
    let mut members = vec![
        (cell.exe.clone(), exe, 0o755),
        ("NOTICE".to_owned(), b"notice\n".to_vec(), 0o644),
        ("IDENTITY.txt".to_owned(), identity(cell), 0o644),
    ];
    for name in &cell.runtime {
        members.push((name.clone(), b"runtime\n".to_vec(), 0o644));
    }
    for notice in &cell.notices {
        members.push((format!("notices/{notice}"), b"notice\n".to_vec(), 0o644));
    }
    members.push(("LICENSE".to_owned(), b"license\n".to_vec(), 0o644));
    members
}

fn stage(cell: Cell, members: Members) -> Fixture {
    let dir = dx_test_scratch::tempdir("dx-release-");
    for sub in ["out", "rebuild", "template", "checkout"] {
        fs::create_dir_all(dir.path().join(sub)).expect("mkdir");
    }
    for (source, _) in CONSUMER_FILES {
        fs::write(dir.path().join("template").join(source), source).expect("template");
    }
    fs::write(dir.path().join("checkout").join(".bazelversion"), "9.0.0\n").expect("bazelversion");
    let archive = dir.path().join("out").join(cell.archive_name());
    let refs: Vec<(&str, &[u8], u32)> = members
        .iter()
        .map(|member| (member.0.as_str(), member.1.as_slice(), member.2))
        .collect();
    dx_deploy_tools::archive_tree(&refs, &archive).expect("archive");
    drop(members);
    let bytes = fs::read(&archive).expect("read archive");
    let sha = dx_digest::sha256_hex(&bytes);
    let mut sidecar = archive.clone().into_os_string();
    sidecar.push(".sha256");
    fs::write(&sidecar, format!("{sha}  {}\n", cell.archive_name())).expect("sidecar");
    let rebuild = dir.path().join("rebuild").join(cell.archive_name());
    fs::write(&rebuild, &bytes).expect("rebuild");
    let accept_licenses = if cell.os == "windows" {
        vec![FIXTURE_LICENSE.to_owned()]
    } else {
        Vec::new()
    };
    let inputs = QualifyInputs {
        runner_os: cell.os.clone(),
        runner_arch: cell.machine.clone(),
        cell,
        archive,
        rebuild,
        work: dir.path().join("work"),
        sha: "a".repeat(40),
        version: "1.2.3".to_owned(),
        workflow_ref: "devhusdk/rules_dx/.github/workflows/release-cells.yml@refs/tags/v1.2.3"
            .to_owned(),
        workflow_sha: "b".repeat(40),
        run_id: "77".to_owned(),
        job: "cell (dx-linux-x86_64)".to_owned(),
        consumer: Some(Consumer {
            template: dir.path().join("template"),
            checkout: dir.path().join("checkout"),
            accept_licenses,
        }),
        symbols: None,
    };
    Fixture { _dir: dir, inputs }
}

fn synthetic(format: &str, tweak: impl FnOnce(&mut Members)) -> Fixture {
    let cell = synthetic_cell(format);
    let mut members = members_of(&cell, synthetic_exe());
    tweak(&mut members);
    stage(cell, members)
}

fn verdict_of(record: &CellRecord, name: &str) -> (Verdict, String) {
    let check = record
        .checks
        .iter()
        .find(|check| check.name == name)
        .expect("check");
    (check.verdict, check.detail.clone())
}

fn assert_failed(record: &CellRecord, name: &str, want: &str) {
    let (verdict, detail) = verdict_of(record, name);
    assert_eq!(verdict, Verdict::Failed, "{name}: {detail}");
    assert_eq!(detail, want, "{name}");
    assert_eq!(record.result, Verdict::Failed);
}

fn read_error(path: &Path) -> io::Error {
    fs::read(path).expect_err("unreadable")
}

fn sha256_of(path: &Path) -> String {
    dx_digest::sha256_hex(&fs::read(path).expect("read"))
}

fn moved_exe(fixture: &Fixture) -> PathBuf {
    fixture
        .inputs
        .work
        .join(MOVED_DIR)
        .join(&fixture.inputs.cell.exe)
}

fn check_names(record: &CellRecord) -> Vec<&str> {
    record
        .checks
        .iter()
        .map(|check| check.name.as_str())
        .collect()
}

#[test]
fn qualify_passes_the_host_binary_in_tar_gz_and_zip() {
    for format in FORMATS {
        let (cell, exe) = host_cell(format);
        let members = members_of(&cell, exe.clone());
        let fixture = stage(cell.clone(), members);
        let runner = FakeRunner::new();
        let record = qualify(&fixture.inputs, &runner);
        assert_eq!(check_names(&record), CHECKS, "{format}");
        assert!(
            record
                .checks
                .iter()
                .all(|check| check.verdict == Verdict::Ok),
            "{format}: {:#?}",
            record.checks
        );
        assert_eq!(record.result, Verdict::Ok, "{format}");
        assert_eq!(record.schema, RECORD_SCHEMA, "{format}");
        assert_eq!(record.binary.machine, cell.machine, "{format}");
        assert_eq!(
            record.binary.sha256,
            dx_digest::sha256_hex(&exe),
            "{format}"
        );
        assert_eq!(record.binary.bytes, wide(exe.len()), "{format}");
        assert_eq!(record.archive.name, cell.archive_name(), "{format}");
        assert_eq!(
            record.members.len(),
            4usize.saturating_add(cell.runtime.len())
        );
        let exe_name = cell.exe.clone();
        let accept = if cell.os == "windows" {
            format!(" --accept-license {FIXTURE_LICENSE}")
        } else {
            String::new()
        };
        assert_eq!(
            *runner.calls.borrow(),
            vec![
                format!("{exe_name} help in {INSTALL_DIR}"),
                format!("{exe_name} --version in {INSTALL_DIR}"),
                format!("{exe_name} --version in {MOVED_DIR}"),
                format!(
                    "{exe_name} init --apply --no-generate --workspace {}{accept} in consumer",
                    fixture.inputs.work.join(CONSUMER_DIR).display()
                ),
                format!("{exe_name} generate --apply in consumer"),
                format!("{exe_name} build //... in consumer"),
                format!("{exe_name} test //... in consumer"),
                format!("{exe_name} check //... in consumer"),
            ]
        );
        assert!(
            fixture
                .inputs
                .work
                .join(MOVED_DIR)
                .join(&cell.exe)
                .is_file()
        );
        assert!(!fixture.inputs.work.join(INSTALL_DIR).exists(), "{format}");
    }
}

#[test]
fn qualify_passes_a_synthetic_cell_and_round_trips_the_record() {
    for format in FORMATS {
        let fixture = synthetic(format, |_| {});
        let record = qualify(&fixture.inputs, &FakeRunner::new());
        assert_eq!(record.result, Verdict::Ok, "{:#?}", record.checks);
        assert_eq!(record.binary.format, "elf");
        assert!(record.binary.bytes > 0, "{format}");
        assert_eq!(record.binary.abi, "static");
        assert_eq!(
            record.binary.needed,
            ["libc.so.6", "libextra.so.1", "libm.so.6"]
        );
        let text = record.render().expect("render");
        assert!(text.is_ascii(), "{format}");
        let back: CellRecord = serde_json::from_str(&text).expect("parse");
        assert_eq!(back, record, "{format}");
    }
}

#[test]
fn qualify_passes_a_gnu_binary_with_only_system_imports() {
    let mut cell = synthetic_cell("tar.gz");
    cell.runtime.clear();
    let exe = elf(
        EM_X86_64,
        &["libc.so.6", "libgcc_s.so.1", "ld-linux-x86-64.so.2"],
    );
    let members = members_of(&cell, exe);
    let record = qualify(&stage(cell, members).inputs, &FakeRunner::new());
    assert_eq!(
        verdict_of(&record, "imports").0,
        Verdict::Ok,
        "{:#?}",
        record.checks
    );
    assert_eq!(record.result, Verdict::Ok, "{:#?}", record.checks);
}

#[test]
fn qualify_rejects_a_wrong_architecture_binary() {
    let (cell, exe) = host_cell("tar.gz");
    let patched = patch_machine(&exe);
    let fixture = stage(cell.clone(), members_of(&cell, patched.clone()));
    let record = qualify(&fixture.inputs, &FakeRunner::new());
    assert_failed(
        &record,
        "binary",
        &format!(
            "machine {}, want {}",
            dx_binfmt::machine(&patched).expect("machine"),
            cell.machine
        ),
    );
    let fixture_2 = synthetic("tar.gz", |members| {
        members[0].1 = patch_machine(&synthetic_exe());
    });
    let record_2 = qualify(&fixture_2.inputs, &FakeRunner::new());
    assert_failed(&record_2, "binary", "machine aarch64, want x86_64");
}

#[test]
fn qualify_rejects_a_binary_for_another_os() {
    let mut cell = synthetic_cell("zip");
    cell.os = "windows".to_owned();
    let members = members_of(&cell, synthetic_exe());
    let record = qualify(&stage(cell, members).inputs, &FakeRunner::new());
    assert_failed(&record, "binary", "container elf, want pe");
    assert_failed(
        &record,
        "imports",
        "not shipped and not a system import: [\"libc.so.6\", \"libm.so.6\"]",
    );
    let mut cell_2 = synthetic_cell("tar.gz");
    cell_2.os = "macos".to_owned();
    let members_2 = members_of(&cell_2, synthetic_exe());
    let record_2 = qualify(&stage(cell_2, members_2).inputs, &FakeRunner::new());
    assert_failed(&record_2, "binary", "container elf, want macho");
}

#[test]
fn qualify_rejects_fat_and_unreadable_binaries() {
    let fixture = synthetic("tar.gz", |members| {
        members[0].1 = fat(&[macho(0x0100_0007), macho(0x0100_000c)]);
    });
    let record = qualify(&fixture.inputs, &FakeRunner::new());
    assert_failed(&record, "binary", "want one image, found 2");
    assert_failed(&record, "imports", "no image: want one image, found 2");
    let fixture_2 = synthetic("tar.gz", |members| members[0].1 = b"#!/bin/sh\n".to_vec());
    let record_2 = qualify(&fixture_2.inputs, &FakeRunner::new());
    assert_failed(
        &record_2,
        "binary",
        "unknown binary format: Could not read file magic",
    );
    let fixture_3 = synthetic("tar.gz", |members| members[0].0 = "other".to_owned());
    let record_3 = qualify(&fixture_3.inputs, &FakeRunner::new());
    assert_failed(
        &record_3,
        "members",
        "missing [\"dx\"], unexpected [\"other\"]",
    );
    assert_failed(
        &record_3,
        "binary",
        &format!(
            "cannot read dx: {}",
            read_error(&fixture_3.inputs.work.join("absent"))
        ),
    );
}

#[test]
fn qualify_rejects_a_missing_runtime_member() {
    let fixture = synthetic("zip", |members| {
        members.retain(|member| member.0 != "libextra.so.1");
    });
    let record = qualify(&fixture.inputs, &FakeRunner::new());
    assert_failed(
        &record,
        "members",
        "missing [\"libextra.so.1\"], unexpected []",
    );
    let mut cell = synthetic_cell("zip");
    cell.runtime.clear();
    let members = members_of(&cell, synthetic_exe());
    let record_2 = qualify(&stage(cell, members).inputs, &FakeRunner::new());
    assert_eq!(verdict_of(&record_2, "members").0, Verdict::Ok);
    assert_failed(
        &record_2,
        "imports",
        "not shipped and not a system import: [\"libextra.so.1\"]",
    );
}

#[test]
fn qualify_checks_runtime_notices() {
    let mut cell = synthetic_cell("zip");
    cell.notices = vec!["demo_runtime".to_owned()];
    let members = members_of(&cell, synthetic_exe());
    let record = qualify(
        &stage(cell.clone(), members.clone()).inputs,
        &FakeRunner::new(),
    );
    assert_eq!(verdict_of(&record, "members").0, Verdict::Ok);
    let dropped: Members = members
        .iter()
        .filter(|member| member.0 != "notices/demo_runtime")
        .cloned()
        .collect();
    let record_2 = qualify(&stage(cell.clone(), dropped).inputs, &FakeRunner::new());
    assert_failed(
        &record_2,
        "members",
        "missing [\"notices/demo_runtime\"], unexpected []",
    );
    cell.notices.clear();
    let record_3 = qualify(&stage(cell, members).inputs, &FakeRunner::new());
    assert_failed(
        &record_3,
        "members",
        "missing [], unexpected [\"notices/demo_runtime\"]",
    );
}

#[test]
fn qualify_rejects_an_extra_member_bad_modes_and_identity() {
    let fixture = synthetic("tar.gz", |members| {
        members.push(("stray.txt".to_owned(), b"x".to_vec(), 0o644));
    });
    let record = qualify(&fixture.inputs, &FakeRunner::new());
    assert_failed(&record, "members", "missing [], unexpected [\"stray.txt\"]");
    let fixture_2 = synthetic("zip", |members| {
        members[0].2 = 0o644;
        members[1].2 = 0o755;
    });
    let record_2 = qualify(&fixture_2.inputs, &FakeRunner::new());
    let extracted = if cfg!(unix) {
        "; extracted dx is not mode 755"
    } else {
        ""
    };
    assert_failed(
        &record_2,
        "mode",
        &format!("NOTICE has mode 755; dx has mode 644{extracted}"),
    );
    let fixture_3 = synthetic("tar.gz", |members| {
        members[2].1 = b"name: dx-other\narch: aarch64\nos: linux\n".to_vec();
    });
    let record_3 = qualify(&fixture_3.inputs, &FakeRunner::new());
    assert_failed(
        &record_3,
        "identity",
        "IDENTITY name is Some(\"dx-other\"), want \"dx-linux-x86_64\"; IDENTITY arch is Some(\"aarch64\"), want \"x86_64\"",
    );
}

#[test]
fn qualify_compares_the_symbols_rebuild() {
    let fixture = synthetic("zip", |_| {});
    let dir = fixture.inputs.work.parent().expect("dir").to_path_buf();
    let archive = dir.join("out").join("dx-pdb.zip");
    let rebuild = dir.join("rebuild").join("dx-pdb.zip");
    fs::write(&archive, b"pdb").expect("archive");
    fs::write(&rebuild, b"pdb").expect("rebuild");
    let mut inputs = fixture.inputs;
    inputs.symbols = Some(Symbols {
        archive: archive.clone(),
        rebuild: rebuild.clone(),
    });
    let record = qualify(&inputs, &FakeRunner::new());
    assert_eq!(verdict_of(&record, "determinism").0, Verdict::Ok);
    fs::write(&rebuild, b"other pdb").expect("rebuild");
    let record_2 = qualify(&inputs, &FakeRunner::new());
    assert_failed(
        &record_2,
        "determinism",
        &format!(
            "symbols rebuild is {}, symbols archive is {}",
            sha256_of(&rebuild),
            sha256_of(&archive)
        ),
    );
}

#[test]
fn qualify_rejects_format_name_digest_and_rebuild_mismatches() {
    let fixture = synthetic("zip", |_| {});
    let mut inputs = fixture.inputs.clone();
    inputs.cell.format = "tar.gz".to_owned();
    let record = qualify(&inputs, &FakeRunner::new());
    assert_failed(&record, "format", "archive is zip, want tar.gz");
    let renamed = fixture.inputs.archive.with_file_name("renamed.zip");
    let _unused = fs::copy(&fixture.inputs.archive, &renamed).expect("copy");
    let mut inputs_2 = fixture.inputs;
    inputs_2.archive = renamed;
    let record_2 = qualify(&inputs_2, &FakeRunner::new());
    assert_failed(
        &record_2,
        "format",
        "archive is named renamed.zip, want dx-linux-x86_64.zip",
    );
    let mut missing_sidecar = inputs_2.archive.into_os_string();
    missing_sidecar.push(".sha256");
    assert_failed(
        &record_2,
        "digest",
        &format!(
            "cannot read the .sha256 sidecar: {}",
            read_error(Path::new(&missing_sidecar))
        ),
    );
    let fixture_2 = synthetic("tar.gz", |_| {});
    let mut sidecar = fixture_2.inputs.archive.clone().into_os_string();
    sidecar.push(".sha256");
    fs::write(&sidecar, "0000  x\n").expect("sidecar");
    fs::write(&fixture_2.inputs.rebuild, b"other bytes").expect("rebuild");
    let record_3 = qualify(&fixture_2.inputs, &FakeRunner::new());
    let archive_sha = sha256_of(&fixture_2.inputs.archive);
    assert_failed(
        &record_3,
        "digest",
        &format!("sidecar lists \"0000\", archive is {archive_sha}"),
    );
    assert_failed(
        &record_3,
        "determinism",
        &format!(
            "rebuild is {}, archive is {archive_sha}; cannot extract {}: archive listing: the archive does not look like a .tar.gz archive",
            sha256_of(&fixture_2.inputs.rebuild),
            fixture_2.inputs.rebuild.display()
        ),
    );
    fs::write(&sidecar, format!("\\{archive_sha}  dir\\x\n")).expect("sidecar");
    let record_4 = qualify(&fixture_2.inputs, &FakeRunner::new());
    assert_eq!(verdict_of(&record_4, "digest").0, Verdict::Ok);
    fs::remove_file(&fixture_2.inputs.rebuild).expect("rm");
    let rebuild_error = format!(
        "cannot read {}: {}",
        fixture_2.inputs.rebuild.display(),
        read_error(&fixture_2.inputs.rebuild)
    );
    let record_5 = qualify(
        &QualifyInputs {
            work: fixture_2.inputs.work.join("again"),
            ..fixture_2.inputs
        },
        &FakeRunner::new(),
    );
    assert_failed(&record_5, "determinism", &rebuild_error);
}

#[test]
fn qualify_blocks_every_later_check_when_extraction_fails() {
    let fixture = synthetic("tar.gz", |_| {});
    fs::write(&fixture.inputs.archive, b"junk").expect("junk");
    let record = qualify(&fixture.inputs, &FakeRunner::new());
    assert_failed(&record, "format", "archive is unknown, want tar.gz");
    assert_failed(
        &record,
        "extract",
        "cannot extract: archive listing: the archive does not look like a .tar.gz archive",
    );
    for name in &CHECKS[4..] {
        assert_failed(&record, name, "blocked: extract failed");
    }
    assert_eq!(check_names(&record), CHECKS);
    assert_eq!(record.members, Vec::<Member>::new());
    fs::remove_file(&fixture.inputs.archive).expect("rm");
    let archive_error = format!(
        "cannot read {}: {}",
        fixture.inputs.archive.display(),
        read_error(&fixture.inputs.archive)
    );
    let record_2 = qualify(
        &QualifyInputs {
            work: fixture.inputs.work.join("again"),
            ..fixture.inputs.clone()
        },
        &FakeRunner::new(),
    );
    assert_failed(&record_2, "format", &archive_error);
    assert_failed(&record_2, "digest", &archive_error);
    assert_eq!(record_2.archive.bytes, 0);
}

#[test]
fn qualify_rejects_failed_runs_relocation_and_consumers() {
    let fixture = synthetic("tar.gz", |_| {});
    let mut runner = FakeRunner::new();
    runner.version = "dx 0.0.1\n".to_owned();
    let record = qualify(&fixture.inputs, &runner);
    assert_failed(
        &record,
        "run",
        "version printed \"dx 0.0.1\", want it to contain \"1.2.3\"",
    );
    assert_failed(
        &record,
        "relocate",
        "version printed \"dx 0.0.1\", want it to contain \"1.2.3\"",
    );
    let fixture_2 = synthetic("tar.gz", |_| {});
    let mut runner_2 = FakeRunner::new();
    runner_2.fail = vec!["test"];
    let record_2 = qualify(&fixture_2.inputs, &runner_2);
    assert_failed(
        &record_2,
        "consumer",
        &format!(
            "{} test //... failed: test broke",
            moved_exe(&fixture_2).display()
        ),
    );
    assert_eq!(verdict_of(&record_2, "run").0, Verdict::Ok);
    let fixture_3 = synthetic("tar.gz", |_| {});
    let mut runner_3 = FakeRunner::new();
    runner_3.fail = vec!["init"];
    let record_3 = qualify(&fixture_3.inputs, &runner_3);
    assert_failed(
        &record_3,
        "consumer",
        &format!(
            "stage: {} init --apply --no-generate --workspace {} failed: init broke",
            moved_exe(&fixture_3).display(),
            fixture_3.inputs.work.join(CONSUMER_DIR).display()
        ),
    );
    assert_eq!(
        *runner_3.calls.borrow(),
        [
            format!("dx help in {INSTALL_DIR}"),
            format!("dx --version in {INSTALL_DIR}"),
            format!("dx --version in {MOVED_DIR}"),
            format!(
                "dx init --apply --no-generate --workspace {} in {CONSUMER_DIR}",
                fixture_3.inputs.work.join(CONSUMER_DIR).display()
            ),
        ]
    );
    let fixture_4 = synthetic("tar.gz", |_| {});
    let moved = fixture_4.inputs.work.join(MOVED_DIR);
    fs::create_dir_all(moved.join("keep")).expect("blocker");
    let record_4 = qualify(&fixture_4.inputs, &FakeRunner::new());
    let empty = fixture_4.inputs.work.join("empty");
    fs::create_dir_all(&empty).expect("empty");
    let blocked = fs::rename(&empty, &moved).expect_err("blocked");
    assert_failed(
        &record_4,
        "relocate",
        &format!("cannot move the install: {blocked}"),
    );
    assert_eq!(verdict_of(&record_4, "consumer").0, Verdict::Ok);
}

#[test]
fn qualify_marks_a_missing_consumer_skipped_and_not_ok() {
    let fixture = synthetic("tar.gz", |_| {});
    let inputs = QualifyInputs {
        consumer: None,
        ..fixture.inputs
    };
    let record = qualify(&inputs, &FakeRunner::new());
    assert_eq!(
        verdict_of(&record, "consumer"),
        (Verdict::Skipped, "no --consumer".to_owned())
    );
    assert_eq!(record.result, Verdict::Failed);
}

pub(crate) fn matrix_json(cells: &[Cell]) -> String {
    serde_json::json!({"schema": MATRIX_SCHEMA, "cells": cells}).to_string()
}

type CellEdit = fn(&mut Cell);

#[test]
fn parse_matrix_reads_cells_and_rejects_bad_ones() {
    let cell = synthetic_cell("tar.gz");
    assert_eq!(
        parse_matrix(&matrix_json(slice::from_ref(&cell))).expect("matrix"),
        vec![cell.clone()]
    );
    let unknown = |field, value: &str, allowed: &'static [&'static str]| CellProblem::Unknown {
        field,
        value: value.to_owned(),
        allowed,
    };
    let not_top_level = |kind, name: &str| CellProblem::NotTopLevel {
        kind,
        name: name.to_owned(),
    };
    let listed_twice = |kind, name: &str| CellProblem::ListedTwice {
        kind,
        name: name.to_owned(),
    };
    let bad_name = |name: &str| {
        CellProblem::BadName(dx_deploy_tools::member_name_error(name).expect("refused"))
    };
    let cases: Vec<(CellEdit, CellProblem)> = vec![
        (
            |entry| entry.os = "solaris".to_owned(),
            unknown("os", "solaris", &OSES),
        ),
        (
            |entry| entry.machine = "arm64".to_owned(),
            unknown("machine", "arm64", &MACHINES),
        ),
        (
            |entry| entry.format = "rar".to_owned(),
            unknown("format", "rar", &FORMATS),
        ),
        (|entry| entry.arch.clear(), CellProblem::EmptyNameOrArch),
        (|entry| entry.name.clear(), CellProblem::EmptyNameOrArch),
        (
            |entry| entry.exe = "bin/dx".to_owned(),
            not_top_level("member", "bin/dx"),
        ),
        (|entry| entry.exe = "a=b".to_owned(), bad_name("a=b")),
        (
            |entry| entry.runtime = vec!["NOTICE".to_owned()],
            listed_twice("member", "NOTICE"),
        ),
        (
            |entry| entry.notices = vec!["a/b".to_owned()],
            not_top_level("notice", "a/b"),
        ),
        (
            |entry| entry.notices = vec!["x".to_owned(), "x".to_owned()],
            listed_twice("notice", "x"),
        ),
        (
            |entry| entry.notices = vec!["a=b".to_owned()],
            bad_name("a=b"),
        ),
    ];
    for (edit, want) in cases {
        let mut bad = cell.clone();
        edit(&mut bad);
        match parse_matrix(&matrix_json(slice::from_ref(&bad))) {
            Err(CellError::MatrixCell {
                cell: name,
                problem,
            }) => {
                assert_eq!((name, problem), (bad.name, want));
            }
            other => panic!("{want}: {other:?}"),
        }
    }
    assert!(matches!(
        parse_matrix(&matrix_json(&[])),
        Err(CellError::MatrixEmpty)
    ));
    assert!(matches!(
        parse_matrix(&matrix_json(&[cell.clone(), cell.clone()])),
        Err(CellError::MatrixDuplicate { cell: name }) if name == cell.name
    ));
    assert!(matches!(
        parse_matrix(r#"{"schema":"release-matrix/v2","cells":[]}"#),
        Err(CellError::MatrixSchema { schema }) if schema == "release-matrix/v2"
    ));
    assert!(matches!(
        parse_matrix(r#"{"schema":"release-matrix/v1","cells":[],"extra":1}"#),
        Err(CellError::MatrixJson(_))
    ));
}

pub(crate) fn release() -> Release {
    let dir = dx_test_scratch::tempdir("dx-release-");
    fs::create_dir_all(dir.path().join("records")).expect("records");
    fs::create_dir_all(dir.path().join("archives")).expect("archives");
    let mut matrix = Vec::new();
    for format in FORMATS {
        let mut cell = synthetic_cell(format);
        cell.name = format!("dx-linux-x86_64-{}", format.replace('.', "-"));
        let fixture = stage(cell.clone(), members_of(&cell, synthetic_exe()));
        let record = qualify(&fixture.inputs, &FakeRunner::new());
        assert_eq!(record.result, Verdict::Ok, "{:#?}", record.checks);
        fs::write(
            dir.path()
                .join("records")
                .join(format!("{}.json", cell.name)),
            record.render().expect("render"),
        )
        .expect("record");
        let _unused = fs::copy(
            &fixture.inputs.archive,
            dir.path().join("archives").join(cell.archive_name()),
        )
        .expect("archive");
        fs::write(
            dir.path()
                .join("archives")
                .join(format!("{}.sha256", cell.archive_name())),
            format!("{}  {}\n", record.archive.sha256, cell.archive_name()),
        )
        .expect("sidecar");
        matrix.push(cell);
    }
    fs::write(dir.path().join("records").join("README.txt"), "ignored").expect("txt");
    Release {
        dir,
        matrix,
        expected: Expected {
            sha: "a".repeat(40),
            version: "1.2.3".to_owned(),
            workflow_ref: "devhusdk/rules_dx/.github/workflows/release-cells.yml@refs/tags/v1.2.3"
                .to_owned(),
        },
    }
}

fn tar_errors(reasons: &[String]) -> Vec<String> {
    reasons
        .iter()
        .map(|reason| format!("cell dx-linux-x86_64-tar-gz: {reason}"))
        .collect()
}

#[test]
fn verify_accepts_every_qualified_cell_in_matrix_order() {
    let release = release();
    let records = release.verify().expect("verified");
    let cells: Vec<&str> = records.iter().map(|record| record.cell.as_str()).collect();
    assert_eq!(cells, ["dx-linux-x86_64-tar-gz", "dx-linux-x86_64-zip"]);
}

#[test]
fn verify_rejects_stale_identity_wrong_runner_and_machine() {
    let release = release();
    release.edit(TAR, |value| {
        value["sha"] = "c".repeat(40).into();
        value["version"] = "1.2.4".into();
        value["workflow_ref"] = "fork/.github/workflows/x.yml@refs/heads/main".into();
        value["runner"]["os"] = "macos".into();
        value["runner"]["arch"] = "aarch64".into();
        value["binary"]["machine"] = "aarch64".into();
    });
    assert_eq!(
        release.errors(),
        tar_errors(&[
            format!("sha is \"{}\", want \"{}\"", "c".repeat(40), "a".repeat(40)),
            "version is \"1.2.4\", want \"1.2.3\"".to_owned(),
            format!(
                "workflow_ref is \"fork/.github/workflows/x.yml@refs/heads/main\", want \"{}\"",
                release.expected.workflow_ref
            ),
            "runner os is \"macos\", want \"linux\"".to_owned(),
            "runner arch is \"aarch64\", want \"x86_64\"".to_owned(),
            "binary machine is \"aarch64\", want \"x86_64\"".to_owned(),
        ])
    );
}

#[test]
fn verify_rejects_a_swapped_or_missing_archive() {
    let release = release();
    let archive = release.archives().join("dx-linux-x86_64-tar-gz.tar.gz");
    let recorded = sha256_of(&archive);
    fs::write(&archive, b"swapped").expect("swap");
    assert_eq!(
        release.errors(),
        tar_errors(&[format!(
            "archive dx-linux-x86_64-tar-gz.tar.gz hashes to {}, record says {recorded}",
            sha256_of(&archive)
        )])
    );
    fs::remove_file(&archive).expect("rm");
    let cannot_read = |path: &Path| format!("cannot read {}: {}", path.display(), read_error(path));
    assert_eq!(release.errors(), tar_errors(&[cannot_read(&archive)]));
    release.edit(TAR, |value| {
        value["archive"]["name"] = "other.tar.gz".into();
    });
    assert_eq!(
        release.errors(),
        tar_errors(&[
            "archive name is \"other.tar.gz\", want \"dx-linux-x86_64-tar-gz.tar.gz\"".to_owned(),
            cannot_read(&release.archives().join("other.tar.gz")),
        ])
    );
}

#[test]
fn verify_rejects_failed_skipped_and_missing_checks() {
    let release = release();
    release.edit(TAR, |value| {
        let check = value["checks"]
            .as_array_mut()
            .expect("checks")
            .iter_mut()
            .find(|check| check["name"] == "consumer")
            .expect("consumer check");
        check["verdict"] = "skipped".into();
        check["detail"] = "no --consumer".into();
        value["result"] = "failed".into();
    });
    assert_eq!(
        release.errors(),
        tar_errors(&[
            "check consumer is Skipped: no --consumer".to_owned(),
            "result is Failed".to_owned(),
        ])
    );
    release.edit(TAR, |value| {
        drop(value["checks"].as_array_mut().expect("checks").pop());
    });
    assert_eq!(
        release.errors(),
        tar_errors(&[
            format!(
                "checks are {:?}, want {CHECKS:?}",
                &CHECKS[..CHECKS.len().saturating_sub(1)]
            ),
            "result is Failed".to_owned(),
        ])
    );
}

#[test]
fn verify_rejects_missing_duplicate_unknown_and_malformed_records() {
    let release = release();
    let records = release.records();
    let copy = records.join("zz-copy.json");
    let _unused = fs::copy(records.join(TAR), &copy).expect("copy");
    assert_eq!(
        release.errors(),
        tar_errors(&[format!("duplicate record {}", copy.display())])
    );
    fs::remove_file(&copy).expect("rm");
    let unknown = records.join("unknown.json");
    fs::rename(records.join(TAR), &unknown).expect("mv");
    release.edit("unknown.json", |value| {
        value["cell"] = "dx-plan9-x86_64".into();
    });
    let no_record = "cell dx-linux-x86_64-tar-gz: no record".to_owned();
    let stray = |problem: &str| format!("record {}: {problem}", unknown.display());
    assert_eq!(
        release.errors(),
        [stray("unknown cell \"dx-plan9-x86_64\""), no_record.clone()]
    );
    release.edit("unknown.json", |value| {
        value["schema"] = "release-cell/v0".into();
    });
    assert_eq!(
        release.errors(),
        [
            stray("schema \"release-cell/v0\", want \"release-cell/v1\""),
            no_record.clone()
        ]
    );
    release.edit("unknown.json", |value| value["extra"] = 1u64.into());
    let unknown_field = stray(
        &serde_json::from_str::<CellRecord>(&fs::read_to_string(&unknown).expect("read"))
            .expect_err("unknown field")
            .to_string(),
    );
    assert_eq!(release.errors(), [unknown_field.clone(), no_record.clone()]);
    let dir = records.join("dir.json");
    fs::create_dir_all(&dir).expect("dir");
    assert_eq!(
        release.errors(),
        [
            format!(
                "cannot read {}: {}; rename or remove the folder with this name",
                dir.display(),
                read_error(&dir)
            ),
            unknown_field,
            no_record
        ]
    );
    let nope = release.dir.path().join("nope");
    let missing = verify(
        &release.matrix,
        &nope,
        &release.archives(),
        &release.expected,
    )
    .expect_err("no dir");
    assert_eq!(
        missing,
        [
            format!(
                "cannot read records {}: {}",
                nope.display(),
                fs::read_dir(&nope).expect_err("no dir")
            ),
            "cell dx-linux-x86_64-tar-gz: no record".to_owned(),
            "cell dx-linux-x86_64-zip: no record".to_owned(),
        ]
    );
}

#[test]
fn parse_flags_rejects_unknown_missing_repeated_and_valueless_flags() {
    let parse = |args: &[&str]| {
        parse_flags(&strings(args), &["a"], &["b"])
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    assert_eq!(parse(&["--a", "1", "--b", "2"]), Ok(()));
    assert_eq!(
        parse(&["--c", "1"]),
        Err("unknown argument \"--c\"".to_owned())
    );
    assert_eq!(parse(&["a", "1"]), Err("unknown argument \"a\"".to_owned()));
    assert_eq!(parse(&["--a"]), Err("--a needs a value".to_owned()));
    assert_eq!(
        parse(&["--a", "1", "--a", "2"]),
        Err("--a given twice".to_owned())
    );
    assert_eq!(parse(&["--b", "2"]), Err("missing --a".to_owned()));
    assert!(matches!(
        parse_flags(&strings(&["--b", "2"]), &["a"], &["b"]),
        Err(CellError::MissingFlag { name }) if name == "a"
    ));
}

#[test]
fn qualify_main_and_verify_main_run_from_flags() {
    let release = release();
    let fixture = synthetic("tar.gz", |_| {});
    let matrix = release.dir.path().join("matrix.json");
    fs::write(&matrix, matrix_json(slice::from_ref(&fixture.inputs.cell))).expect("matrix");
    let out = release.dir.path().join("record.json");
    let path = |path: &Path| path.to_string_lossy().into_owned();
    let mut args = strings(&["--matrix", &path(&matrix), "--cell", "dx-linux-x86_64"]);
    args.extend(strings(&[
        "--archive",
        &path(&fixture.inputs.archive),
        "--rebuild",
        &path(&fixture.inputs.rebuild),
        "--work",
        &path(&fixture.inputs.work),
        "--sha",
        &"a".repeat(40),
        "--version",
        "1.2.3",
        "--workflow-ref",
        "ref",
        "--workflow-sha",
        "wsha",
        "--run-id",
        "9",
        "--job",
        "cell",
        "--out",
        &path(&out),
        "--consumer",
        &path(&fixture.inputs.consumer.as_ref().expect("consumer").template),
        "--checkout",
        &path(&fixture.inputs.consumer.as_ref().expect("consumer").checkout),
    ]));
    let record = qualify_main(&args, &FakeRunner::new()).expect("qualify");
    assert_eq!(record.runner.os, OS);
    assert_eq!(record.runner.arch, ARCH);
    assert_eq!(record.run_id, "9");
    let written: CellRecord =
        serde_json::from_str(&fs::read_to_string(&out).expect("out")).expect("record");
    assert_eq!(written, record);
    let (_, record_out) = parse_qualify_args(&args, "linux", "x86_64").expect("parse");
    assert_eq!(record_out, out);
    let mut bad = args.clone();
    bad[3] = "dx-nope".to_owned();
    assert_eq!(
        parse_qualify_args(&bad, "linux", "x86_64")
            .expect_err("unknown cell")
            .to_string(),
        "unknown cell \"dx-nope\""
    );
    let mut bad_2 = args.clone();
    let at = bad_2.len().saturating_sub(5);
    let under_file = matrix.join("record.json");
    bad_2[at] = path(&under_file);
    assert_eq!(
        qualify_main(&bad_2, &FakeRunner::new())
            .expect_err("unwritable")
            .to_string(),
        format!(
            "cannot write {}: {} is not a directory",
            under_file.display(),
            matrix.display()
        )
    );
    let mut bad_3 = args.clone();
    let missing = release.dir.path().join("missing.json");
    bad_3[1] = path(&missing);
    assert_eq!(
        qualify_main(&bad_3, &FakeRunner::new())
            .expect_err("no matrix")
            .to_string(),
        format!(
            "cannot read {}: {}",
            missing.display(),
            read_error(&missing)
        )
    );
    assert_eq!(
        qualify_main(&strings(&["--sha"]), &FakeRunner::new())
            .expect_err("no value")
            .to_string(),
        "--sha needs a value"
    );
}

#[test]
fn verify_main_runs_from_flags() {
    let release = release();
    let path = |path: &Path| path.to_string_lossy().into_owned();
    let full_matrix = release.dir.path().join("full.json");
    fs::write(&full_matrix, matrix_json(&release.matrix)).expect("matrix");
    let verify_args = |sha: &str| {
        strings(&[
            "--matrix",
            &path(&full_matrix),
            "--records",
            &path(&release.records()),
            "--archives",
            &path(&release.archives()),
            "--sha",
            sha,
            "--version",
            "1.2.3",
            "--workflow-ref",
            &release.expected.workflow_ref,
        ])
    };
    let (ok, summary) = verify_main(&verify_args(&"a".repeat(40))).expect("verify");
    assert!(ok);
    assert_eq!(summary, qualified_lines(&release));
    let (stale_ok, stale) = verify_main(&verify_args("stale")).expect("stale");
    assert!(!stale_ok);
    let rejected = format!("  sha is \"{}\", want \"stale\"", "a".repeat(40));
    assert_eq!(
        stale.lines().collect::<Vec<_>>(),
        [
            "dx-linux-x86_64-tar-gz rejected",
            &rejected,
            "dx-linux-x86_64-zip rejected",
            &rejected
        ]
    );
    assert_eq!(
        verify_main(&strings(&["--records", "r"]))
            .expect_err("no matrix")
            .to_string(),
        "missing --matrix"
    );
    let parsed = parse_verify_args(&verify_args("s")).expect("parse");
    assert_eq!(parsed.matrix, release.matrix);
    assert_eq!(parsed.expected.sha, "s");
}

fn qualified_lines(release: &Release) -> String {
    release
        .verify()
        .expect("verified")
        .iter()
        .map(|record| {
            format!(
                "{} qualified {} sha256 {} sha {} version 1.2.3 job cell (dx-linux-x86_64) run 77\n",
                record.cell,
                record.archive.name,
                sha256_of(&release.archives().join(&record.archive.name)),
                "a".repeat(40)
            )
        })
        .collect::<Vec<_>>()
        .concat()
}

#[test]
fn verify_each_reports_every_cell_separately() {
    let release = release();
    release.edit(TAR, |value| value["version"] = "9.9.9".into());
    fs::remove_file(release.records().join("dx-linux-x86_64-zip.json")).expect("remove");
    fs::write(release.records().join("junk.json"), "{").expect("junk");
    let verification = verify_each(
        &release.matrix,
        &release.records(),
        &release.archives(),
        &release.expected,
    );
    assert!(!verification.ok());
    assert_eq!(verification.stray.len(), 1);
    let names: Vec<&str> = verification
        .cells
        .iter()
        .map(|outcome| outcome.cell.as_str())
        .collect();
    assert_eq!(names, ["dx-linux-x86_64-tar-gz", "dx-linux-x86_64-zip"]);
    assert!(!verification.cells[0].qualified());
    assert!(verification.cells[0].record.is_some());
    assert_eq!(
        verification.cells[0].reasons,
        ["version is \"9.9.9\", want \"1.2.3\""]
    );
    assert_eq!(
        verification.stray,
        [format!(
            "record {}: EOF while parsing an object at line 1 column 1",
            release.records().join("junk.json").display()
        )]
    );
    assert_eq!(verification.cells[1].reasons, ["no record"]);
}

#[test]
fn verify_each_accepts_a_clean_release() {
    let release = release();
    let verification = verify_each(
        &release.matrix,
        &release.records(),
        &release.archives(),
        &release.expected,
    );
    assert!(verification.ok());
    assert!(verification.cells.iter().all(CellOutcome::qualified));
}

#[test]
fn verify_each_ignores_sbom_files_in_the_records_dir() {
    let release = release();
    fs::write(
        release.records().join("dx-linux-x86_64.tar.gz.spdx.json"),
        "{}",
    )
    .expect("write sbom");
    let verification = verify_each(
        &release.matrix,
        &release.records(),
        &release.archives(),
        &release.expected,
    );
    assert!(verification.ok(), "{:?}", verification.stray);
}

#[test]
fn render_verification_lists_every_cell_in_matrix_order() {
    let broken = release();
    broken.edit(TAR, |value| value["version"] = "9.9.9".into());
    fs::remove_file(broken.records().join("dx-linux-x86_64-zip.json")).expect("remove");
    fs::write(broken.records().join("junk.json"), "{").expect("junk");
    let verification = verify_each(
        &broken.matrix,
        &broken.records(),
        &broken.archives(),
        &broken.expected,
    );
    let text = render_verification(&verification);
    let stray = format!(
        "stray: record {}: EOF while parsing an object at line 1 column 1",
        broken.records().join("junk.json").display()
    );
    assert_eq!(
        text.lines().collect::<Vec<_>>(),
        [
            "dx-linux-x86_64-tar-gz rejected",
            "  version is \"9.9.9\", want \"1.2.3\"",
            "dx-linux-x86_64-zip rejected",
            "  no record",
            &stray
        ]
    );
    let clean = release();
    let text_2 = render_verification(&verify_each(
        &clean.matrix,
        &clean.records(),
        &clean.archives(),
        &clean.expected,
    ));
    assert_eq!(text_2, qualified_lines(&clean));
}

#[test]
fn printed_version_takes_the_first_dx_line() {
    assert_eq!(
        printed_version("dx 1.2.3\nother\n").expect("version"),
        "1.2.3"
    );
    assert_eq!(
        printed_version("banner\ndx 0.4.0-rc.1 (abc)\ndx 9\n").expect("version"),
        "0.4.0-rc.1 (abc)"
    );
    assert_eq!(
        printed_version("").expect_err("empty").to_string(),
        "no `dx <version>` line in \"\""
    );
    drop(printed_version("dx \nfoo\n").expect_err("must fail"));
    drop(printed_version("dxx 1\n").expect_err("must fail"));
}

#[test]
fn version_main_asks_the_executable() {
    let exe = ["--exe", "/bin/dx"].map(str::to_owned);
    assert_eq!(
        version_main(&exe, &FakeRunner::new()).expect("version"),
        "1.2.3"
    );
    let mut runner = FakeRunner::new();
    runner.fail = vec!["--version"];
    assert_eq!(
        version_main(&exe, &runner).expect_err("failed").to_string(),
        "/bin/dx --version failed: --version broke"
    );
    runner = FakeRunner::new();
    runner.version = "nothing\n".to_owned();
    drop(version_main(&exe, &runner).expect_err("must fail"));
    assert_eq!(
        version_main(&[], &FakeRunner::new())
            .expect_err("no exe")
            .to_string(),
        "missing --exe"
    );
}

fn consumer_of(fixture: &Fixture) -> Consumer {
    fixture.inputs.consumer.clone().expect("consumer")
}

type Arg = (String, Option<String>);

#[test]
fn consumer_module_overrides_rules_dx_with_the_escaped_checkout_only() {
    for checkout in ["C:\\src\\\"rules\"", "/src"] {
        let module = consumer_module(SNIPPET, Path::new(checkout)).expect("module");
        let calls: Vec<(String, Vec<Arg>)> = ModuleFile::parse(&module)
            .expect("consumer MODULE.bazel parses")
            .calls()
            .iter()
            .map(|call| {
                let args = call
                    .named
                    .iter()
                    .map(|(key, _)| (key.clone(), call.str(key).map(str::to_owned)))
                    .collect();
                (call.name.clone(), args)
            })
            .collect();
        let arg = |key: &str, value: &str| (key.to_owned(), Some(value.to_owned()));
        assert_eq!(
            calls,
            [
                ("module".to_owned(), vec![arg("name", CONSUMER_MODULE)]),
                (
                    "bazel_dep".to_owned(),
                    vec![arg("name", "rules_dx"), arg("version", "0.0.0")]
                ),
                (
                    "local_path_override".to_owned(),
                    vec![arg("module_name", "rules_dx"), arg("path", checkout)]
                ),
            ],
            "{module}"
        );
    }
}

#[test]
fn consumer_module_drops_the_init_header_and_module_call() {
    let init = format!("# dx: yours; dx adds its missing lines\n{SNIPPET}");
    let module = consumer_module(&init, Path::new("/src")).expect("module");
    assert_eq!(
        module_names(&module),
        [Some(CONSUMER_MODULE.to_owned())],
        "{module}"
    );
    let multi =
        "module(\n    name = \"x\",\n)\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";
    let module_2 = consumer_module(multi, Path::new("/src")).expect("module");
    assert_eq!(
        module_names(&module_2),
        [Some(CONSUMER_MODULE.to_owned())],
        "{module_2}"
    );
}

#[test]
fn consumer_module_replaces_the_release_override_with_the_checkout() {
    let init = format!(
        "{SNIPPET}\narchive_override(\n    module_name = \"rules_dx\",\n    urls = [\"https://example.invalid/a.tar.gz\"],\n)\n"
    );
    let module = consumer_module(&init, Path::new("/src")).expect("module");
    let overrides: Vec<String> = ModuleFile::parse(&module)
        .expect("consumer MODULE.bazel parses")
        .calls()
        .iter()
        .filter(|call| call.name.ends_with("_override"))
        .map(|call| call.name.clone())
        .collect();
    assert_eq!(overrides, ["local_path_override"], "{module}");
}

fn module_names(module: &str) -> Vec<Option<String>> {
    ModuleFile::parse(module)
        .expect("consumer MODULE.bazel parses")
        .calls_named("module")
        .map(|call| call.str("name").map(str::to_owned))
        .collect()
}

#[test]
fn consumer_module_rejects_bad_snippets() {
    for snippet in [
        "",
        &SNIPPET.repeat(2),
        "bazel_dep(name = \"rules_dx\", version = \"1\")\nlocal_path_override(\n)\n",
    ] {
        assert!(
            consumer_module(snippet, Path::new("/src")).is_err(),
            "{snippet}"
        );
    }
}

#[test]
fn stage_consumer_renames_files_runs_init_and_restages_over_a_stale_dir() {
    let fixture = synthetic("tar.gz", |_| {});
    let consumer = consumer_of(&fixture);
    let work = &fixture.inputs.work;
    fs::create_dir_all(work.join(CONSUMER_DIR)).expect("stale");
    fs::write(work.join(CONSUMER_DIR).join("stale"), "x").expect("stale file");
    let runner = FakeRunner::new();
    let dir = stage_consumer(&consumer, Path::new("dx"), work, false, &runner).expect("stage");
    assert_eq!(dir, work.join(CONSUMER_DIR));
    assert!(!dir.join("stale").exists());
    assert_eq!(
        fs::read_to_string(dir.join("BUILD.bazel")).expect("build"),
        "consumer.BUILD.bazel"
    );
    assert_eq!(
        fs::read_to_string(dir.join("src/lib.rs")).expect("lib"),
        "lib.rs"
    );
    assert_eq!(
        fs::read_to_string(dir.join(".bazelversion")).expect("version"),
        "9.0.0\n"
    );
    let module = fs::read_to_string(dir.join("MODULE.bazel")).expect("module");
    assert_eq!(
        module,
        consumer_module(SNIPPET, &consumer.checkout).expect("module")
    );
    assert!(!dir.join("patches").exists());
    assert_eq!(
        fs::read_to_string(dir.join("config/BUILD.bazel")).expect("config"),
        CONSUMER_CONFIG_BUILD
    );
    let calls = runner.calls.borrow();
    assert!(
        calls
            .iter()
            .any(|call| call == "dx generate --apply in consumer"),
        "{calls:?}"
    );
    assert!(!dir.join(".bazelrc").exists());
}

#[test]
fn stage_consumer_writes_the_windows_flags_after_the_init_bazelrc() {
    let fixture = synthetic("tar.gz", |_| {});
    let consumer = consumer_of(&fixture);
    let work = &fixture.inputs.work;
    let runner = FakeRunner::new();
    let dir = stage_consumer(&consumer, Path::new("dx"), work, true, &runner).expect("stage");
    assert_eq!(
        fs::read_to_string(dir.join(".bazelrc")).expect("rc"),
        "startup --output_user_root=C:/bz\nstartup --windows_enable_symlinks\n"
    );
}

#[test]
fn stage_consumer_reports_each_stage_that_fails() {
    let fixture = synthetic("tar.gz", |_| {});
    let work = &fixture.inputs.work;
    let run = |consumer: &Consumer, runner: &FakeRunner| {
        stage_consumer(consumer, Path::new("dx"), work, false, runner)
            .expect_err("stage fails")
            .to_string()
    };
    let good = consumer_of(&fixture);
    let missing = Consumer {
        template: work.join("nowhere"),
        ..good.clone()
    };
    let not_copied = |path: PathBuf| {
        format!(
            "stage: cannot copy {}: {}",
            path.display(),
            read_error(&path)
        )
    };
    assert_eq!(
        run(&missing, &FakeRunner::new()),
        not_copied(work.join("nowhere").join("consumer.BUILD.bazel"))
    );
    let no_version = Consumer {
        checkout: work.join("nowhere"),
        ..good.clone()
    };
    assert_eq!(
        run(&no_version, &FakeRunner::new()),
        not_copied(work.join("nowhere").join(".bazelversion"))
    );
    let consumer_dir = work.join(CONSUMER_DIR);
    let mut runner = FakeRunner::new();
    runner.fail = vec!["init"];
    assert_eq!(
        run(&good, &runner),
        format!(
            "stage: dx init --apply --no-generate --workspace {} failed: init broke",
            consumer_dir.display()
        )
    );
    let mut runner_2 = FakeRunner::new();
    runner_2.fail = vec!["generate"];
    assert_eq!(
        run(&good, &runner_2),
        "stage: dx generate --apply failed: generate broke"
    );
    let mut runner_3 = FakeRunner::new();
    runner_3.snippet = None;
    let module = consumer_dir.join("MODULE.bazel");
    assert_eq!(
        run(&good, &runner_3),
        format!(
            "stage: dx init wrote no MODULE.bazel: cannot read {}: {}",
            module.display(),
            read_error(&module)
        )
    );
    let mut runner_4 = FakeRunner::new();
    runner_4.snippet = Some("");
    assert_eq!(
        run(&good, &runner_4),
        "stage: dx init snippet must declare rules_dx exactly once: \"\""
    );
    let inside = Consumer {
        checkout: work.clone(),
        ..good
    };
    assert_eq!(
        run(&inside, &FakeRunner::new()),
        format!(
            "stage: {} is inside the checkout {}",
            consumer_dir.display(),
            work.display()
        )
    );
}

#[test]
fn parse_qualify_args_needs_consumer_and_checkout_together() {
    let fixture = synthetic("tar.gz", |_| {});
    let consumer = consumer_of(&fixture);
    let base: Vec<String> = [
        "matrix",
        "cell",
        "archive",
        "rebuild",
        "work",
        "sha",
        "version",
        "workflow-ref",
        "workflow-sha",
        "run-id",
        "job",
        "out",
    ]
    .iter()
    .flat_map(|name| [format!("--{name}"), "x".to_owned()])
    .collect();
    for (flag, want) in [
        ("consumer", "--consumer needs --checkout"),
        ("checkout", "--checkout needs --consumer"),
    ] {
        let mut args = base.clone();
        args.extend([
            format!("--{flag}"),
            consumer.template.to_string_lossy().into_owned(),
        ]);
        assert_eq!(
            parse_qualify_args(&args, "linux", "x86_64")
                .unwrap_err()
                .to_string(),
            want
        );
    }
    let licenses = |list: &str| {
        let mut args = base.clone();
        args.extend(["--accept-licenses".to_owned(), list.to_owned()]);
        args
    };
    assert_eq!(
        parse_qualify_args(&licenses("a"), "linux", "x86_64")
            .unwrap_err()
            .to_string(),
        "--accept-licenses needs --consumer"
    );
    assert_eq!(
        parse_qualify_args(&licenses("a,,b"), "linux", "x86_64")
            .unwrap_err()
            .to_string(),
        "--accept-licenses \"a,,b\" has an empty id"
    );
    assert_eq!(
        parse_license_ids("a, b").expect("ids"),
        vec!["a".to_owned(), "b".to_owned()]
    );
}

#[test]
fn rename_with_retry_moves_and_gives_up() {
    let dir = dx_test_scratch::tempdir("dx-release-");
    let from = dir.path().join("from");
    let to = dir.path().join("to");
    let none = Duration::ZERO;
    drop(rename_with_retry(&from, &to, 3, none).expect_err("must fail"));
    fs::create_dir_all(&from).expect("mkdir");
    rename_with_retry(&from, &to, 3, none).expect("rename");
    assert!(to.is_dir() && !from.exists());
    fs::create_dir_all(&from).expect("mkdir");
    fs::create_dir_all(to.join("keep")).expect("blocker");
    drop(rename_with_retry(&from, &to, 3, none).expect_err("must fail"));
    assert!(from.is_dir() && to.join("keep").is_dir());
}

#[test]
fn consumer_check_failure_carries_the_patch() {
    let patch = "--- a/BUILD.bazel\n+++ b/BUILD.bazel\n@@ -1 +1 @@\n-old\n+new";
    let mut runner = FakeRunner::new();
    runner.fail = vec!["check"];
    runner.fail_stdout = patch;
    let fixture = synthetic("tar.gz", |_| {});
    let record = qualify(&fixture.inputs, &runner);
    assert_failed(
        &record,
        "consumer",
        &format!(
            "{} check //... failed: check broke\nstdout: {patch}",
            moved_exe(&fixture).display()
        ),
    );
}

#[test]
fn ran_keeps_head_and_tail_of_long_stdout() {
    struct Loud(String);
    impl Runner for Loud {
        fn run(&self, _: &Path, _: &[&str], _: &Path) -> RunOutput {
            RunOutput::new(false, self.0.clone(), String::new())
        }
    }
    let text = format!("HEAD{}\u{e9}{}TAIL", "x".repeat(6000), "y".repeat(6000));
    let error = ran(&Loud(text), Path::new("dx"), &["check"], Path::new("."))
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        format!(
            "dx check failed\nstdout: HEAD{}\n...\n{}TAIL",
            "x".repeat(STDOUT_HEAD.saturating_sub(4)),
            "y".repeat(STDOUT_TAIL.saturating_sub(4))
        )
    );
}

#[test]
fn clip_cuts_on_char_boundaries() {
    let head = format!("{}\u{e9}{}", "x".repeat(2999), "y".repeat(3000));
    assert_eq!(
        clip(&head),
        format!("{}\n...\n{}", "x".repeat(2999), "y".repeat(1000))
    );
    let tail = format!("{}\u{e9}{}", "x".repeat(3000), "y".repeat(999));
    assert_eq!(
        clip(&tail),
        format!("{}\n...\n{}", "x".repeat(3000), "y".repeat(999))
    );
}

#[test]
fn cell_errors_keep_their_sources() {
    let json = parse_matrix("{").expect_err("json");
    assert!(matches!(json, CellError::MatrixJson(_)), "{json:?}");
    assert!(json.source().is_some());

    let dir = dx_test_scratch::tempdir("dx-release-");
    let missing = dir.path().join("missing.json");
    let read = read_matrix(&missing.to_string_lossy()).expect_err("no matrix");
    assert!(
        matches!(&read, CellError::Io(PathIoError::Read { source, path: _path })
            if source.kind() == io::ErrorKind::NotFound),
        "{read:?}"
    );
    assert!(read.source().is_some());

    let fixture = synthetic("tar.gz", |_| {});
    let consumer = Consumer {
        template: fixture.inputs.work.join("nowhere"),
        ..consumer_of(&fixture)
    };
    let stage = stage_consumer(
        &consumer,
        Path::new("dx"),
        &fixture.inputs.work,
        false,
        &FakeRunner::new(),
    )
    .expect_err("no template");
    let chain = stage.source().and_then(|copy| copy.source()).is_some();
    let CellError::Stage(inner) = stage else {
        panic!("not a stage error");
    };
    assert!(
        matches!(inner.as_ref(), CellError::Copy { source, .. }
            if source.kind() == io::ErrorKind::NotFound),
        "{inner:?}"
    );
    assert!(chain);

    let mut runner = FakeRunner::new();
    runner.fail = vec!["--version"];
    let command =
        ran(&runner, Path::new("dx"), &["--version"], Path::new(".")).expect_err("command fails");
    assert!(
        matches!(&command, CellError::Command { command: line, .. } if line == "dx --version"),
        "{command:?}"
    );

    let file = dir.path().join("file");
    fs::write(&file, "").expect("file");
    let write = path_io::write_scratch(&file.join("record.json"), b"")
        .map_err(CellError::from)
        .expect_err("parent is a file");
    assert!(
        matches!(write, CellError::Io(PathIoError::Write { .. })),
        "{write:?}"
    );
    assert_eq!(
        write.to_string(),
        format!(
            "cannot write {}: {} is not a directory",
            file.join("record.json").display(),
            file.display()
        )
    );
}
