use alloc::fmt;
use core::error::Error;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_path::host::Os;
use std::path::Path;

const SYSTEM_IMPORTS: [(&str, &[&str]); 3] = [
    (
        "linux",
        &[
            "ld-linux-aarch64.so.1",
            "ld-linux-x86-64.so.2",
            "libc.so.6",
            "libdl.so.2",
            "libgcc_s.so.1",
            "libm.so.6",
            "libpthread.so.0",
            "librt.so.1",
        ],
    ),
    (
        "macos",
        &[
            "/System/Library/Frameworks/*",
            "/usr/lib/libSystem.B.dylib",
            "/usr/lib/libc++.1.dylib",
            "/usr/lib/libiconv.2.dylib",
            "/usr/lib/libobjc.A.dylib",
            "/usr/lib/libresolv.9.dylib",
        ],
    ),
    (
        "windows",
        &[
            "advapi32.dll",
            "api-ms-win-*",
            "authz.dll",
            "bcrypt.dll",
            "bcryptprimitives.dll",
            "crypt32.dll",
            "dbghelp.dll",
            "dnsapi.dll",
            "icuuc.dll",
            "iphlpapi.dll",
            "kernel32.dll",
            "mpr.dll",
            "ncrypt.dll",
            "netapi32.dll",
            "ntdll.dll",
            "ole32.dll",
            "oleaut32.dll",
            "psapi.dll",
            "secur32.dll",
            "shell32.dll",
            "synchronization.dll",
            "ucrtbase.dll",
            "user32.dll",
            "userenv.dll",
            "version.dll",
            "winhttp.dll",
            "winmm.dll",
            "ws2_32.dll",
        ],
    ),
];

#[inline]
#[must_use]
pub fn import_allowed(os: &str, needed: &str, runtime: &[String]) -> bool {
    let fold = |text: &str| {
        if os == Os::Windows.as_str() {
            text.to_ascii_lowercase()
        } else {
            text.to_owned()
        }
    };
    let folded = fold(needed);
    let base = folded.rsplit('/').next().unwrap_or_default();
    if runtime.iter().any(|member| fold(member) == base) {
        return true;
    }
    SYSTEM_IMPORTS
        .iter()
        .filter(|entry| entry.0 == os)
        .flat_map(|entry| entry.1.iter())
        .any(|pattern| glob_match(&folded, pattern))
}

fn glob_match(needed: &str, pattern: &str) -> bool {
    pattern
        .strip_suffix('*')
        .map_or_else(|| needed == pattern, |prefix| needed.starts_with(prefix))
}

fn os_for(format: &str) -> &'static str {
    match format {
        "elf" => Os::Linux.as_str(),
        "macho" => Os::Macos.as_str(),
        _ => Os::Windows.as_str(),
    }
}

fn matches_pattern(os: &str, needed: &str, pattern: &str) -> bool {
    if os == Os::Windows.as_str() {
        glob_match(&needed.to_ascii_lowercase(), &pattern.to_ascii_lowercase())
    } else {
        glob_match(needed, pattern)
    }
}

fn missing_imports(image_bytes: &[u8], members: &[String], provides: &[String]) -> Vec<String> {
    let Ok(images) = dx_binfmt::inspect(image_bytes) else {
        return Vec::new();
    };
    let mut missing: Vec<String> = Vec::new();
    for image in images {
        let os = os_for(image.format.name());
        for needed in &image.needed {
            let base = needed.rsplit('/').next().unwrap_or_default();
            if !import_allowed(os, needed, members)
                && !provides.iter().any(|name| {
                    matches_pattern(os, needed, name) || matches_pattern(os, base, name)
                })
                && !missing.contains(needed)
            {
                missing.push(needed.clone());
            }
        }
    }
    missing
}

#[derive(Debug)]
pub(crate) enum ImportsError {
    Findings(Vec<ImportFinding>),
    NoMembers,
    NotNamePath(String),
    Read(PathIoError),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ImportFinding {
    NotImage {
        member: String,
        source: dx_binfmt::Error,
    },
    NotShipped {
        imports: Vec<String>,
        member: String,
    },
}

impl fmt::Display for ImportFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NotImage {
                ref member,
                ref source,
            } => write!(f, "{member}: not a readable binary image: {source}"),
            Self::NotShipped {
                ref imports,
                ref member,
            } => write!(
                f,
                "{member}: not shipped and not a system import: {imports:?}"
            ),
        }
    }
}

impl fmt::Display for ImportsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Findings(ref findings) => {
                for (index, finding) in findings.iter().enumerate() {
                    let separator = if index == 0 { "" } else { "\n" };
                    write!(f, "{separator}{finding}")?;
                }
                Ok(())
            }
            Self::NoMembers => f.write_str("need at least one <member=path>"),
            Self::NotNamePath(ref pair) => write!(f, "member {pair:?} must be <name=path>"),
            Self::Read(ref source) => source.fmt(f),
        }
    }
}

impl Error for ImportsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Read(ref source) => Some(source),
            Self::Findings(_) | Self::NoMembers | Self::NotNamePath(_) => None,
        }
    }
}

pub(crate) fn check_imports(args: &[String]) -> Result<(), ImportsError> {
    let mut checks: Vec<&str> = Vec::new();
    let mut provides: Vec<String> = Vec::new();
    let mut rest = args;
    while let Some((flag, tail)) = rest.split_first()
        && let Some((value, after)) = tail.split_first()
    {
        match flag.as_str() {
            "--check" => checks.push(value),
            "--provides" => provides.push(value.clone()),
            _ => break,
        }
        rest = after;
    }
    let mut members: Vec<(&str, &str)> = Vec::new();
    for pair in rest {
        let (name, path) = pair
            .split_once('=')
            .ok_or_else(|| ImportsError::NotNamePath(pair.clone()))?;
        members.push((name, path));
    }
    if members.is_empty() {
        return Err(ImportsError::NoMembers);
    }
    let shipped: Vec<String> = members
        .iter()
        .map(|member| member.0.rsplit('/').next().unwrap_or_default().to_owned())
        .collect();
    let mut findings = Vec::new();
    for member in &members {
        let (name, path) = *member;
        if !checks.is_empty() && !checks.contains(&name) {
            continue;
        }
        let bytes = path_io::read(Path::new(path)).map_err(ImportsError::Read)?;
        if !checks.is_empty()
            && let Err(source) = dx_binfmt::inspect(&bytes)
        {
            findings.push(ImportFinding::NotImage {
                member: name.to_owned(),
                source,
            });
            continue;
        }
        let missing = missing_imports(&bytes, &shipped, &provides);
        if !missing.is_empty() {
            findings.push(ImportFinding::NotShipped {
                imports: missing,
                member: name.to_owned(),
            });
        }
    }
    if findings.is_empty() {
        Ok(())
    } else {
        Err(ImportsError::Findings(findings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_testing::cli::strings;
    use std::fs;

    fn le(value: u64, width: usize) -> Vec<u8> {
        (0..width)
            .map(|index| {
                let shift = u32::try_from(index).unwrap_or_default().saturating_mul(8);
                let byte = value.checked_shr(shift).unwrap_or_default() & 0xff;
                u8::try_from(byte).unwrap_or_default()
            })
            .collect()
    }

    fn put(image: &mut Vec<u8>, at: usize, bytes: &[u8]) {
        let end = at.saturating_add(bytes.len());
        if image.len() < end {
            image.resize(end, 0);
        }
        image[at..end].copy_from_slice(bytes);
    }

    fn put_le(image: &mut Vec<u8>, at: usize, value: u64, width: usize) {
        put(image, at, &le(value, width));
    }

    fn wide(value: usize) -> u64 {
        u64::try_from(value).unwrap_or_default()
    }

    fn elf(machine: u16, needed: &[&str]) -> Vec<u8> {
        let mut image = vec![0u8; 64];
        put(&mut image, 0, &[0x7f, b'E', b'L', b'F', 2, 1, 1, 0]);
        put_le(&mut image, 16, 2, 2);
        put_le(&mut image, 18, u64::from(machine), 2);
        put_le(&mut image, 20, 1, 4);
        put_le(&mut image, 52, 64, 2);
        put_le(&mut image, 54, 56, 2);
        put_le(&mut image, 58, 64, 2);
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
            dynamic.extend_from_slice(&le(1, 8));
            dynamic.extend_from_slice(&le(*offset, 8));
        }
        for (tag, value) in [(5u64, wide(strings_at)), (10, wide(strings.len()))] {
            dynamic.extend_from_slice(&le(tag, 8));
            dynamic.extend_from_slice(&le(value, 8));
        }
        dynamic.extend_from_slice(&[0u8; 16]);
        put(&mut image, dynamic_at, &dynamic);
        let file_end = wide(dynamic_at.saturating_add(dynamic.len()));
        put_le(&mut image, 32, 64, 8);
        put_le(&mut image, 56, 2, 2);
        for (index, (kind, at, size)) in [
            (1u64, 0u64, file_end),
            (2, wide(dynamic_at), wide(dynamic.len())),
        ]
        .into_iter()
        .enumerate()
        {
            let base = 64usize.saturating_add(index.saturating_mul(56));
            put_le(&mut image, base, kind, 4);
            put_le(&mut image, base.saturating_add(8), at, 8);
            put_le(&mut image, base.saturating_add(16), at, 8);
            put_le(&mut image, base.saturating_add(32), size, 8);
            put_le(&mut image, base.saturating_add(40), size, 8);
        }
        let headers_at = dynamic_at
            .saturating_add(dynamic.len())
            .div_ceil(8)
            .saturating_mul(8);
        let sections = [
            (0u64, 0usize, 0usize, 0u64, 0u64),
            (3, strings_at, strings.len(), 0, 0),
            (6, dynamic_at, dynamic.len(), 1, 16),
        ];
        for (index, (kind, at, size, link, entsize)) in sections.into_iter().enumerate() {
            let base = headers_at.saturating_add(index.saturating_mul(64));
            put_le(&mut image, base.saturating_add(4), kind, 4);
            put_le(&mut image, base.saturating_add(24), wide(at), 8);
            put_le(&mut image, base.saturating_add(32), wide(size), 8);
            put_le(&mut image, base.saturating_add(40), link, 4);
            put_le(&mut image, base.saturating_add(48), 8, 8);
            put_le(&mut image, base.saturating_add(56), entsize, 8);
        }
        put_le(&mut image, 40, wide(headers_at), 8);
        put_le(&mut image, 60, 3, 2);
        put_le(&mut image, 62, 1, 2);
        image
    }

    #[test]
    fn import_allowed_matches_system_lists_runtime_and_windows_case() {
        let runtime = vec!["VCRUNTIME140.dll".to_owned()];
        assert!(import_allowed("windows", "KERNEL32.dll", &[]));
        assert!(import_allowed(
            "windows",
            "api-ms-win-crt-runtime-l1-1-0.dll",
            &[]
        ));
        assert!(import_allowed("windows", "vcruntime140.dll", &runtime));
        assert!(!import_allowed("windows", "vcruntime140.dll", &[]));
        assert!(import_allowed("macos", "/usr/lib/libSystem.B.dylib", &[]));
        assert!(import_allowed(
            "macos",
            "/System/Library/Frameworks/Security.framework/Versions/A/Security",
            &[]
        ));
        assert!(import_allowed(
            "macos",
            "@rpath/libfoo.dylib",
            &["libfoo.dylib".to_owned()]
        ));
        assert!(!import_allowed(
            "macos",
            "/opt/homebrew/lib/libfoo.dylib",
            &[]
        ));
        assert!(import_allowed("linux", "libc.so.6", &[]));
        assert!(import_allowed("linux", "libgcc_s.so.1", &[]));
        assert!(!import_allowed("linux", "LIBC.so.6", &[]));
        assert!(!import_allowed("linux", "libssl.so.3", &[]));
        assert!(!import_allowed("solaris", "libc.so.6", &[]));
    }

    #[test]
    fn missing_imports_reports_unshipped_and_honours_provides() {
        let image = elf(62, &["libc.so.6", "libstdc++.so.6", "libqt.so.6"]);
        assert_eq!(
            missing_imports(&image, &[], &[]),
            strings(&["libqt.so.6", "libstdc++.so.6"])
        );
        assert_eq!(
            missing_imports(&image, &strings(&["libstdc++.so.6"]), &strings(&["libqt*"])),
            Vec::<String>::new()
        );
    }

    fn pe_importing(dll: &str) -> Vec<u8> {
        let mut image = vec![0u8; 0x400];
        put(&mut image, 0, b"MZ");
        put_le(&mut image, 0x3c, 0x40, 4);
        put(&mut image, 0x40, b"PE\0\0");
        put_le(&mut image, 0x44, 0x8664, 2);
        put_le(&mut image, 70, 1, 2);
        put_le(&mut image, 84, 240, 2);
        put_le(&mut image, 86, 0x22, 2);
        put_le(&mut image, 88, 0x20b, 2);
        put_le(&mut image, 120, 0x1000, 4);
        put_le(&mut image, 124, 0x200, 4);
        put_le(&mut image, 144, 0x2000, 4);
        put_le(&mut image, 148, 0x200, 4);
        put_le(&mut image, 156, 3, 2);
        put_le(&mut image, 196, 16, 4);
        put(&mut image, 328, b".idata\0\0");
        put_le(&mut image, 336, 0x200, 4);
        put_le(&mut image, 340, 0x1000, 4);
        put_le(&mut image, 344, 0x200, 4);
        put_le(&mut image, 348, 0x200, 4);
        put_le(&mut image, 364, 0xc000_0040, 4);
        put_le(&mut image, 208, 0x1000, 4);
        put_le(&mut image, 212, 40, 4);
        put_le(&mut image, 0x20c, 0x1040, 4);
        put_le(&mut image, 0x210, 0x1080, 4);
        put(&mut image, 0x240, format!("{dll}\0").as_bytes());
        image
    }

    #[test]
    fn windows_app_needs_vcruntime_shipped_but_not_the_ucrt() {
        let app = pe_importing("VCRUNTIME140.dll");
        assert_eq!(
            missing_imports(&app, &strings(&["app.exe"]), &[]),
            strings(&["VCRUNTIME140.dll"])
        );
        let shipped = strings(&["app.exe", "vcruntime140.dll", "msvcp140.dll"]);
        assert_eq!(missing_imports(&app, &shipped, &[]), Vec::<String>::new());
        let ucrt = pe_importing("api-ms-win-crt-runtime-l1-1-0.dll");
        assert_eq!(missing_imports(&ucrt, &[], &[]), Vec::<String>::new());
    }

    #[test]
    fn check_imports_rejects_a_checked_member_that_is_not_an_image() {
        let dir = dx_test_scratch::tempdir("dx-deploy-");
        let core = dir.path().join("_core.pyd");
        fs::write(&core, b"not a library").expect("write core");
        let notes = dir.path().join("NOTICE");
        fs::write(&notes, b"text").expect("write notice");
        let member = |name: &str, path: &Path| format!("{name}={}", path.display());
        let error = check_imports(&[
            "--check".to_owned(),
            "_core.pyd".to_owned(),
            member("_core.pyd", &core),
            member("NOTICE", &notes),
        ])
        .unwrap_err();
        assert!(
            matches!(
                &error,
                ImportsError::Findings(findings)
                    if matches!(findings.as_slice(), [ImportFinding::NotImage { member: named, .. }] if named == "_core.pyd")
            ),
            "{error:?}"
        );
        check_imports(&[member("NOTICE", &notes)]).expect("a plain file passes unchecked");
    }

    #[test]
    fn imports_errors_name_the_member_and_its_imports() {
        let findings = ImportsError::Findings(vec![
            ImportFinding::NotImage {
                member: "a.so".to_owned(),
                source: dx_binfmt::Error("cut short".to_owned()),
            },
            ImportFinding::NotShipped {
                imports: strings(&["libqt.so.6"]),
                member: "app".to_owned(),
            },
        ]);
        assert_eq!(
            findings.to_string(),
            "a.so: not a readable binary image: cut short\napp: not shipped and not a system import: [\"libqt.so.6\"]"
        );
        assert_eq!(
            check_imports(&strings(&["NOTICE"]))
                .unwrap_err()
                .to_string(),
            "member \"NOTICE\" must be <name=path>"
        );
        assert_eq!(
            check_imports(&[]).unwrap_err().to_string(),
            "need at least one <member=path>"
        );
    }

    #[test]
    fn missing_imports_skips_non_images() {
        assert_eq!(
            missing_imports(b"not a library", &[], &[]),
            Vec::<String>::new()
        );
    }
}
