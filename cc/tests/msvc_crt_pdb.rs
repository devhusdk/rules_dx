#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use object::read::archive::ArchiveFile;
    use object::{Object as _, ObjectSection as _};

    const CV_SIGNATURE_C13: u32 = 4;
    const LF_TYPESERVER2: u16 = 0x1515;
    const GUID_AND_AGE: usize = 20;

    fn u16_at(data: &[u8], at: usize) -> Option<u16> {
        data.get(at..at.checked_add(2)?)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u16::from_le_bytes)
    }

    fn type_servers(types: &[u8]) -> Vec<String> {
        let signature = types
            .get(..4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes);
        assert_eq!(signature, Some(CV_SIGNATURE_C13), "a .debug$T section");
        let mut names = Vec::new();
        let mut at = 4;
        while let Some(length) = u16_at(types, at) {
            let end = at + 2 + usize::from(length);
            let record = types.get(at + 2..end).expect("a whole type record");
            if u16_at(record, 0) == Some(LF_TYPESERVER2) {
                let name = record.get(2 + GUID_AND_AGE..).expect("a type server name");
                let name = name.split(|byte| *byte == 0).next().unwrap_or_default();
                names.push(String::from_utf8_lossy(name).into_owned());
            }
            at = end;
        }
        names
    }

    fn archive_type_servers(bytes: &[u8]) -> BTreeSet<String> {
        let archive = ArchiveFile::parse(bytes).expect("a .lib archive");
        let mut names = BTreeSet::new();
        for member in archive.members() {
            let data = member
                .expect("an archive member")
                .data(bytes)
                .expect("member data");
            let Ok(object) = object::File::parse(data) else {
                continue;
            };
            for section in object.sections() {
                if section.name() == Ok(".debug$T") {
                    names.extend(type_servers(section.data().expect("section data")));
                }
            }
        }
        names
    }

    #[test]
    fn every_pdb_a_crt_library_names_sits_next_to_it() {
        let files = dx_testing::env_text("DX_MSVC_CRT_LIBRARIES");
        let staged: BTreeSet<&str> = files.split_whitespace().collect();
        let mut named = 0;
        for library in staged.iter().filter(|path| path.ends_with(".lib")) {
            let dir = Path::new(library).parent().expect("a library directory");
            let bytes = dx_testing::read_bytes(&dx_testing::resolve_runfiles(library));
            for server in archive_type_servers(&bytes) {
                named += 1;
                let name = server.rsplit(['\\', '/']).next().unwrap_or_default();
                let beside = dir.join(name);
                assert!(
                    staged.contains(beside.to_str().expect("a UTF-8 path")),
                    "{library} names {server}, but {} is not staged next to it, so lld-link warns LNK4099",
                    beside.display(),
                );
            }
        }
        assert!(named > 0, "no CRT library names a type server PDB");
    }
}
