//! Every macOS executable the toolchain links carries an `LC_CODE_SIGNATURE` load command, the Xcode toolchain's `x86_64` links included.

#[cfg(test)]
mod tests {
<<<<<<< HEAD
    use std::fs;
    use std::path::Path;

    const MH_MAGIC_64: u32 = 0xfeed_facf;
    const LC_CODE_SIGNATURE: u32 = 0x1d;
    const HEADER_SIZE: usize = 32;

    fn word(bytes: &[u8], at: usize) -> Option<u32> {
        let word = bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(word.try_into().ok()?))
=======

    use std::fs;
    use std::path::Path;

    const MH_MAGIC_64: u32 = 0xfeed_facf;
    const LC_CODE_SIGNATURE: u32 = 0x1d;
    const HEADER_SIZE: usize = 32;

    fn word(bytes: &[u8], at: usize) -> Option<u32> {
        let word = bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_ne_bytes(word.try_into().ok()?))
>>>>>>> origin/main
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
<<<<<<< HEAD
            let size_at = at.checked_add(4).ok_or("load command offset overflows")?;
            let size = word(bytes, size_at).ok_or("truncated load command")?;
=======
            let size = word(bytes, at.checked_add(4).ok_or("offset overflow")?)
                .ok_or("truncated load command")?;
>>>>>>> origin/main
            if size == 0 {
                return Err("zero-sized load command".to_owned());
            }
            at = at
                .checked_add(usize::try_from(size).map_err(|error| error.to_string())?)
<<<<<<< HEAD
                .ok_or("load command offset overflows")?;
=======
                .ok_or("offset overflow")?;
>>>>>>> origin/main
        }
        Ok(commands)
    }

    fn has_signature(binary: &Path) -> bool {
        let bytes =
            fs::read(binary).unwrap_or_else(|error| panic!("{}: {error}", binary.display()));
        load_commands(&bytes)
            .unwrap_or_else(|error| panic!("{}: {error}", binary.display()))
            .contains(&LC_CODE_SIGNATURE)
    }

    #[test]
    fn macos_executables_are_ad_hoc_signed() {
        let binaries = dx_testing::env_files("DX_MACOS_SIGNED_BINARIES");
        assert!(!binaries.is_empty(), "no signed binaries");
        for binary in binaries {
            assert!(
                has_signature(&binary),
                "{} has no code signature",
                binary.display()
            );
        }
    }

    #[test]
    fn opting_out_of_ad_hoc_signing_leaves_x86_64_unsigned() {
        let binaries = dx_testing::env_files("DX_MACOS_UNSIGNED_BINARIES");
        assert!(!binaries.is_empty(), "no unsigned binaries");
        for binary in binaries {
            assert!(!has_signature(&binary), "{} is signed", binary.display());
        }
    }

    #[test]
    fn xcode_x86_64_executables_are_ad_hoc_signed() {
        let binaries = dx_testing::env_files("DX_XCODE_SIGNED_BINARIES");
        assert_eq!(binaries.len(), 1, "{binaries:?}");
        for binary in binaries {
            assert!(
                has_signature(&binary),
                "{} has no code signature",
                binary.display()
            );
        }
    }
}
