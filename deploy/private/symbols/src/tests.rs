use super::*;
use object::U64Bytes;
use object::pod::bytes_of;
use std::fs;

const AMD64: u16 = 0x8664;
const ARM: u16 = 183;
const ARM64: u32 = 0x0100_000c;
const BLOCK: usize = 512;
const DIR_AT: usize = BLOCK * 2;
const GUID: [u8; 16] = [7; 16];
const HEADER_LEN: usize = BLOCK * 3;
const MAP_END: usize = BLOCK + 4;
const MH_DSYM: u32 = 0xa;
const MH_EXECUTE: u32 = 2;
const X86: u16 = 62;
const X86_64: u32 = 0x0100_0007;

fn le16(value: u16) -> Vec<u8> {
    bytes_of(&U16Bytes::new(Endianness::Little, value)).to_vec()
}

fn le32(value: u32) -> Vec<u8> {
    bytes_of(&U32Bytes::new(Endianness::Little, value)).to_vec()
}

fn le64(value: u64) -> Vec<u8> {
    bytes_of(&U64Bytes::new(Endianness::Little, value)).to_vec()
}

fn len32(length: usize) -> Vec<u8> {
    le32(u32::try_from(length).expect("fixture sizes are small"))
}

fn to_u64(length: usize) -> u64 {
    u64::try_from(length).expect("fixture sizes are small")
}

fn index(offset: u64) -> usize {
    usize::try_from(offset).expect("fixture offsets are small")
}

fn elf(machine: u16, id: Option<&[u8]>) -> Vec<u8> {
    let shstrtab = b"\0.shstrtab\0.note.gnu.build-id\0";
    let mut note = Vec::new();
    if let Some(build_id) = id {
        note.extend_from_slice(&le32(4));
        note.extend_from_slice(&len32(build_id.len()));
        note.extend_from_slice(&le32(3));
        note.extend_from_slice(b"GNU\0");
        note.extend_from_slice(build_id);
    }
    let str_off = 64_u64;
    let note_off = str_off.wrapping_add(to_u64(shstrtab.len()));
    let sh_off = note_off
        .wrapping_add(to_u64(note.len()))
        .next_multiple_of(8);
    let mut image = vec![0_u8; 64];
    image[..4].copy_from_slice(b"\x7fELF");
    image[4] = 2;
    image[5] = 1;
    image[6] = 1;
    image[16..18].copy_from_slice(&le16(2));
    image[18..20].copy_from_slice(&le16(machine));
    image[20..24].copy_from_slice(&le32(1));
    image[40..48].copy_from_slice(&le64(sh_off));
    image[52..54].copy_from_slice(&le16(64));
    image[58..60].copy_from_slice(&le16(64));
    image[60..62].copy_from_slice(&le16(3));
    image[62..64].copy_from_slice(&le16(1));
    image.extend_from_slice(shstrtab);
    image.extend_from_slice(&note);
    image.resize(index(sh_off), 0);
    image.extend_from_slice(&[0_u8; 64]);
    let section = |name: u32, kind: u32, offset: u64, length: u64| {
        let mut header = vec![0_u8; 64];
        header[0..4].copy_from_slice(&le32(name));
        header[4..8].copy_from_slice(&le32(kind));
        header[24..32].copy_from_slice(&le64(offset));
        header[32..40].copy_from_slice(&le64(length));
        header[48..56].copy_from_slice(&le64(4));
        header
    };
    image.extend(section(1, 3, str_off, to_u64(shstrtab.len())));
    image.extend(section(11, 7, note_off, to_u64(note.len())));
    image
}

fn macho(cputype: u32, filetype: u32, uuid: Option<[u8; 16]>) -> Vec<u8> {
    let mut cmds = Vec::new();
    if let Some(bytes) = uuid {
        cmds.extend_from_slice(&le32(0x1b));
        cmds.extend_from_slice(&le32(24));
        cmds.extend_from_slice(&bytes);
    }
    let mut image = Vec::new();
    image.extend_from_slice(&le32(0xfeed_facf));
    image.extend_from_slice(&le32(cputype));
    image.extend_from_slice(&le32(0));
    image.extend_from_slice(&le32(filetype));
    image.extend_from_slice(&le32(u32::from(uuid.is_some())));
    image.extend_from_slice(&len32(cmds.len()));
    image.extend_from_slice(&le32(0));
    image.extend_from_slice(&le32(0));
    image.extend_from_slice(&cmds);
    image
}

fn msf(info: Option<(&[u8; 16], u32)>, dbi: Option<(u32, u16)>) -> Vec<u8> {
    let mut streams: Vec<Vec<u8>> = vec![Vec::new(); 4_usize];
    if let Some((guid, age)) = info {
        let mut stream = vec![0_u8; 12];
        stream.extend_from_slice(guid);
        stream[8..12].copy_from_slice(&le32(age));
        streams[1] = stream;
    }
    if let Some((age, machine)) = dbi {
        let mut stream = vec![0_u8; 64];
        stream[8..12].copy_from_slice(&le32(age));
        stream[58..60].copy_from_slice(&le16(machine));
        streams[3] = stream;
    }
    let mut dir = len32(streams.len());
    for stream in &streams {
        dir.extend_from_slice(&len32(stream.len()));
    }
    let mut data = Vec::new();
    let mut next = 3_u32;
    for stream in &streams {
        if !stream.is_empty() {
            dir.extend_from_slice(&le32(next));
            data.extend_from_slice(stream);
            data.resize(data.len().next_multiple_of(BLOCK), 0);
            next = next.saturating_add(1);
        }
    }
    let mut image = vec![0_u8; HEADER_LEN];
    image[..MSF_MAGIC.len()].copy_from_slice(MSF_MAGIC);
    image[32..36].copy_from_slice(&len32(BLOCK));
    image[40..44].copy_from_slice(&le32(next));
    image[44..48].copy_from_slice(&len32(dir.len()));
    image[52..56].copy_from_slice(&le32(1));
    image[BLOCK..MAP_END].copy_from_slice(&le32(2));
    image[DIR_AT..DIR_AT.wrapping_add(dir.len())].copy_from_slice(&dir);
    image.extend_from_slice(&data);
    image
}

fn pe_id(guid: [u8; 16], age: u32, machine: u16) -> PeId {
    PeId {
        age,
        guid,
        linker_version: "14.0".to_owned(),
        machine,
        path: "app.pdb".to_owned(),
    }
}

fn argv(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn matching_pair_reports_id_and_arch() {
    let id = [0xab, 0xcd, 0x01];
    let pair = check_pair(&elf(X86, Some(&id)), &elf(X86, Some(&id))).expect("pair");
    assert_eq!(pair.build_id, "abcd01");
    assert_eq!(pair.arch, "x86_64");
}

#[test]
fn rejects_non_elf() {
    let err = check_pair(b"hello world", &elf(X86, Some(&[1])))
        .unwrap_err()
        .to_string();
    assert!(err.contains("not an ELF"), "{err}");
}

#[test]
fn rejects_truncated_file() {
    let good = elf(X86, Some(&[1, 2]));
    let err = check_pair(&good, &good[..70]).unwrap_err().to_string();
    assert!(err.contains("corrupt"), "{err}");
}

#[test]
fn rejects_missing_build_id() {
    let err = check_pair(&elf(X86, None), &elf(X86, Some(&[1])))
        .unwrap_err()
        .to_string();
    assert!(err.contains("no build-id"), "{err}");
}

#[test]
fn rejects_build_id_mismatch() {
    let err = check_pair(&elf(X86, Some(&[1])), &elf(X86, Some(&[2])))
        .unwrap_err()
        .to_string();
    assert!(err.contains("build-id mismatch"), "{err}");
}

#[test]
fn rejects_arch_mismatch() {
    let err = check_pair(&elf(X86, Some(&[1])), &elf(ARM, Some(&[1])))
        .unwrap_err()
        .to_string();
    assert!(err.contains("arch mismatch"), "{err}");
}

#[test]
fn dsym_with_same_uuid_and_arch_pairs() {
    let uuid = [7_u8; 16];
    let pair = check_dsym(
        &macho(ARM64, MH_EXECUTE, Some(uuid)),
        &macho(ARM64, MH_DSYM, Some(uuid)),
    )
    .expect("pair");
    assert_eq!(pair.uuid, "07".repeat(16));
    assert_eq!(pair.arch, "aarch64");
}

#[test]
fn stale_dsym_with_other_uuid_is_rejected() {
    let bin = macho(ARM64, MH_EXECUTE, Some([1; 16]));
    let err = check_dsym(&bin, &macho(ARM64, MH_DSYM, Some([2; 16])))
        .unwrap_err()
        .to_string();
    assert!(err.contains("uuid mismatch"), "{err}");
}

#[test]
fn dsym_for_other_arch_is_rejected() {
    let bin = macho(ARM64, MH_EXECUTE, Some([3; 16]));
    let err = check_dsym(&bin, &macho(X86_64, MH_DSYM, Some([3; 16])))
        .unwrap_err()
        .to_string();
    assert!(err.contains("arch mismatch"), "{err}");
}

#[test]
fn dsym_check_rejects_missing_uuid_and_non_macho() {
    let bin = macho(ARM64, MH_EXECUTE, Some([4; 16]));
    let err = check_dsym(&bin, &macho(ARM64, MH_DSYM, None))
        .unwrap_err()
        .to_string();
    assert!(err.contains("has no LC_UUID"), "{err}");
    let not_macho = check_dsym(&bin, &elf(X86, Some(&[1])))
        .unwrap_err()
        .to_string();
    assert!(not_macho.contains("dSYM is not a"), "{not_macho}");
}

#[test]
fn dwarf_file_needs_exactly_one_file_in_the_bundle() {
    let scratch = dx_test_scratch::scratch("dsym-dwarf-one").unwrap();
    let bundle = scratch.path().to_path_buf();
    let err = dwarf_file(&bundle).unwrap_err().to_string();
    assert!(err.contains("cannot read dSYM"), "{err}");
    let dir = bundle.join("Contents/Resources/DWARF");
    fs::create_dir_all(&dir).unwrap();
    assert!(
        dwarf_file(&bundle)
            .unwrap_err()
            .to_string()
            .contains("found 0")
    );
    assert!(matches!(
        dwarf_file(&bundle),
        Err(SymbolsError::DwarfCount {
            found: 0,
            bundle: _
        })
    ));
    fs::write(dir.join("app"), b"x").unwrap();
    assert_eq!(dwarf_file(&bundle).unwrap(), dir.join("app"));
    fs::write(dir.join("other"), b"y").unwrap();
    assert!(
        dwarf_file(&bundle)
            .unwrap_err()
            .to_string()
            .contains("found 2")
    );
}

#[test]
fn manifest_records_uuid_arch_digest_and_tool() {
    let uuid = [9_u8; 16];
    let scratch = dx_test_scratch::scratch("dsym-manifest").unwrap();
    let root = scratch.path();
    let bin = macho(ARM64, MH_EXECUTE, Some(uuid));
    fs::write(root.join("app"), &bin).unwrap();
    let bundle = root.join("app.dSYM");
    let dir = bundle.join("Contents/Resources/DWARF");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("app"), macho(ARM64, MH_DSYM, Some(uuid))).unwrap();
    let json = dsym_manifest(&root.join("app"), &bundle, "LLVM version 22").unwrap();
    assert_eq!(json["uuid"], "09".repeat(16));
    assert_eq!(json["arch"], "aarch64");
    assert_eq!(json["dwarf"], "Contents/Resources/DWARF/app");
    assert_eq!(json["dsymutil"], "LLVM version 22");
    assert_eq!(json["sha256"], dx_digest::sha256_hex(&bin));
}

#[test]
fn pdb_identity_reads_guid_age_and_machine() {
    let id = pdb_identity(&msf(Some((&GUID, 3)), Some((3, AMD64)))).expect("pdb");
    assert_eq!(
        id,
        PdbId {
            guid: GUID,
            age: 3,
            machine: AMD64
        }
    );
}

#[test]
fn matching_pdb_pairs() {
    let id = pdb_identity(&msf(Some((&GUID, 3)), Some((3, AMD64)))).unwrap();
    let pair = compare_pdb(&pe_id(GUID, 3, AMD64), &id).expect("pair");
    assert_eq!(pair.guid, "07".repeat(16));
    assert_eq!(pair.age, 3);
    assert_eq!(pair.arch, "x86_64");
}

#[test]
fn pdb_guid_mismatch_is_rejected() {
    let id = pdb_identity(&msf(Some((&[9; 16], 3)), Some((3, AMD64)))).unwrap();
    let err = compare_pdb(&pe_id(GUID, 3, AMD64), &id)
        .unwrap_err()
        .to_string();
    assert!(err.contains("guid mismatch"), "{err}");
}

#[test]
fn stale_pdb_age_is_rejected() {
    let id = pdb_identity(&msf(Some((&GUID, 3)), Some((2, AMD64)))).unwrap();
    let err = compare_pdb(&pe_id(GUID, 3, AMD64), &id)
        .unwrap_err()
        .to_string();
    assert!(err.contains("age mismatch"), "{err}");
}

#[test]
fn pdb_machine_mismatch_is_rejected() {
    let id = pdb_identity(&msf(Some((&GUID, 3)), Some((3, 0xaa64)))).unwrap();
    let err = compare_pdb(&pe_id(GUID, 3, AMD64), &id)
        .unwrap_err()
        .to_string();
    assert!(err.contains("arch mismatch"), "{err}");
}

#[test]
fn truncated_pdb_is_rejected() {
    let mut bytes = msf(Some((&GUID, 3)), Some((3, AMD64)));
    bytes.truncate(bytes.len().saturating_sub(BLOCK));
    let err = pdb_identity(&bytes).unwrap_err().to_string();
    assert!(err.contains("truncated or corrupt"), "{err}");
}

#[test]
fn pdb_with_bad_magic_is_rejected() {
    let err = pdb_identity(b"hello world").unwrap_err().to_string();
    assert!(err.contains("not a PDB"), "{err}");
}

#[test]
fn pdb_without_dbi_stream_is_rejected() {
    let err = pdb_identity(&msf(Some((&GUID, 3)), None))
        .unwrap_err()
        .to_string();
    assert!(err.contains("no DBI stream"), "{err}");
}

#[test]
fn pe_codeview_rejects_elf() {
    let err = pe_codeview(&elf(X86, Some(&[1]))).unwrap_err().to_string();
    assert!(err.contains("not a PE file"), "{err}");
}

#[test]
fn entries_reject_bad_flags() {
    assert_eq!(entry::split(&argv(&["symbols_split", "--in"])), 1_i32);
    assert_eq!(entry::dsym(&argv(&["symbols_dsym", "--bogus", "x"])), 1_i32);
    assert_eq!(entry::pdb(&argv(&["symbols_pdb"])), 1_i32);
    assert_eq!(entry::pdb(&[]), 1_i32);
}

#[test]
fn split_without_input_discards_its_outputs() {
    let scratch = dx_test_scratch::scratch("split-entry-missing").unwrap();
    let dir = scratch.path();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    for name in ["stripped", "debug", "manifest"] {
        fs::write(dir.join(name), b"stale").unwrap();
    }
    let code = entry::split(&argv(&[
        "symbols_split",
        "--objcopy",
        &path("objcopy"),
        "--in",
        &path("missing"),
        "--stripped",
        &path("stripped"),
        "--debug",
        &path("debug"),
        "--manifest",
        &path("manifest"),
    ]));
    assert_eq!(code, 1_i32);
    for name in ["stripped", "debug", "manifest"] {
        assert!(!dir.join(name).exists(), "{name} was kept");
    }
}

#[test]
fn dsym_and_pdb_entries_write_no_manifest_on_failure() {
    let scratch = dx_test_scratch::scratch("symbols-entry-fail").unwrap();
    let dir = scratch.path();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let dsym = entry::dsym(&argv(&[
        "symbols_dsym",
        "--dsymutil",
        &path("no-dsymutil"),
        "--in",
        &path("bin"),
        "--bundle",
        &path("bin.dSYM"),
        "--manifest",
        &path("dsym.json"),
    ]));
    assert_eq!(dsym, 1_i32);
    assert!(!dir.join("dsym.json").exists());
    let pdb = entry::pdb(&argv(&[
        "symbols_pdb",
        "--in",
        &path("bin.exe"),
        "--pdb",
        &path("bin.pdb"),
        "--manifest",
        &path("pdb.json"),
    ]));
    assert_eq!(pdb, 1_i32);
    assert!(!dir.join("pdb.json").exists());
}
