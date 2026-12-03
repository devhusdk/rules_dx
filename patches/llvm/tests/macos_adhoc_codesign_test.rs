//! Every macOS executable the toolchain links carries an LC_CODE_SIGNATURE load command.

const MH_MAGIC_64: u32 = 0xfeed_facf;
const LC_CODE_SIGNATURE: u32 = 0x1d;
const HEADER_SIZE: usize = 32;

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let word = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(word.try_into().ok()?))
}

fn load_commands(bytes: &[u8]) -> Result<Vec<u32>, String> {
    if word(bytes, 0) != Some(MH_MAGIC_64) {
        return Err("not a 64-bit little-endian Mach-O".to_owned());
    }
    let count = word(bytes, 16).ok_or("no ncmds")?;
    let mut at = HEADER_SIZE;
    let mut commands = Vec::new();
    for _ in 0..count {
        commands.push(word(bytes, at).ok_or("truncated load command")?);
        let size = word(bytes, at + 4).ok_or("truncated load command")?;
        if size == 0 {
            return Err("zero-sized load command".to_owned());
        }
        at += usize::try_from(size).map_err(|error| error.to_string())?;
    }
    Ok(commands)
}

#[test]
fn macos_executables_are_ad_hoc_signed() {
    let binaries = dx_testing::env_files("DX_MACOS_SIGNED_BINARIES");
    assert_eq!(binaries.len(), 2, "{binaries:?}");
    for binary in binaries {
        let bytes =
            std::fs::read(&binary).unwrap_or_else(|error| panic!("{}: {error}", binary.display()));
        let commands =
            load_commands(&bytes).unwrap_or_else(|error| panic!("{}: {error}", binary.display()));
        assert!(
            commands.contains(&LC_CODE_SIGNATURE),
            "{} has no code signature: {commands:x?}",
            binary.display()
        );
    }
}
