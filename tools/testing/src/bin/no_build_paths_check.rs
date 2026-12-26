use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const MANIFEST_ENV: &str = "DX_NO_BUILD_PATHS_MANIFEST";

const EXECROOT: &str = "/execroot/";

const SANDBOX: &str = "/sandbox/linux-sandbox/";

const CACHE_ENTRY: [&[usize]; 2] = [&[64], &[8, 4, 4, 4, 12]];

fn with_slashes(bytes: &[u8]) -> Vec<u8> {
    let mut slashed = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((&first, after)) = rest.split_first() {
        let separator = first == b'\\';
        slashed.push(if separator { b'/' } else { first });
        rest = if separator {
            after.strip_prefix(b"\\").unwrap_or(after)
        } else {
            after
        };
    }
    slashed
}

fn output_base(real: &str) -> Option<String> {
    let slashed = real.replace('\\', "/");
    let (base, _) = slashed.split_once(EXECROOT)?;
    let base = base.strip_prefix("//?/").unwrap_or(base);
    let base = match base.as_bytes() {
        [_, b':', ..] => base.get(2..)?,
        _ => base,
    };
    Some(format!("{base}/"))
}

fn after_group(rest: &[u8], length: usize) -> Option<&[u8]> {
    let (group, after) = rest.split_at_checked(length)?;
    group
        .iter()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        .then_some(after)
}

fn after_name<'a>(rest: &'a [u8], groups: &[usize]) -> Option<&'a [u8]> {
    let mut rest = rest.strip_prefix(b"/")?;
    for (index, &length) in groups.iter().enumerate() {
        if index > 0 {
            rest = rest.strip_prefix(b"-")?;
        }
        rest = after_group(rest, length)?;
    }
    Some(rest)
}

fn is_cache_entry(rest: &[u8]) -> bool {
    CACHE_ENTRY
        .iter()
        .try_fold(rest, |rest, groups| after_name(rest, groups))
        .is_some_and(|rest| rest.starts_with(b"/"))
}

fn names_build_path(bytes: &[u8], base: Option<&str>) -> bool {
    let slashed = with_slashes(bytes);
    let paths: Vec<&str> = [EXECROOT, SANDBOX].into_iter().chain(base).collect();
    slashed
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'/')
        .filter_map(|(at, _)| slashed.get(at..))
        .any(|rest| {
            paths.iter().any(|path| rest.starts_with(path.as_bytes())) || is_cache_entry(rest)
        })
}

fn add_files(path: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    if !fs::metadata(path)?.is_dir() {
        files.push(path.to_owned());
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        add_files(&entry?.path(), files)?;
    }
    Ok(())
}

fn scan(outputs: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let failed = |path: &Path, err: &io::Error| format!("{}: {err}", path.display());
    let mut files = Vec::new();
    for output in outputs {
        add_files(output, &mut files).map_err(|err| failed(output, &err))?;
    }
    let first = files.first().ok_or("no output files to scan")?;
    let real = fs::canonicalize(first).map_err(|err| failed(first, &err))?;
    let base = output_base(&real.to_string_lossy());
    let mut bad = Vec::new();
    for file in files {
        let bytes = fs::read(&file).map_err(|err| failed(&file, &err))?;
        if names_build_path(&bytes, base.as_deref()) {
            bad.push(file);
        }
    }
    Ok(bad)
}

fn outputs() -> Result<Vec<PathBuf>, String> {
    let manifest_key = env::var(MANIFEST_ENV).map_err(|err| format!("{MANIFEST_ENV}: {err}"))?;
    let found = |key: &str| dx_testing_base::rlocation(key).map_err(|err| err.to_string());
    let manifest = found(&manifest_key)?;
    fs::read_to_string(&manifest)
        .map_err(|err| format!("{}: {err}", manifest.display()))?
        .lines()
        .map(found)
        .collect()
}

fn main() -> ExitCode {
    let lines = match outputs().and_then(|outputs| scan(&outputs)) {
        Ok(bad) if bad.is_empty() => return ExitCode::SUCCESS,
        Ok(bad) => bad
            .iter()
            .map(|file| {
                format!(
                    "names the build directory or a repository cache entry: {}",
                    file.display()
                )
            })
            .collect(),
        Err(error) => vec![error],
    };
    for line in lines {
        drop(writeln!(io::stderr(), "no_build_paths_check: {line}"));
    }
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::{names_build_path, output_base, scan};
    use dx_test_scratch::{tempdir, write_file};
    use std::fs;

    const UUID: &str = "01234567-89ab-cdef-0123-456789abcdef";

    #[test]
    fn finds_every_kind_of_build_path() {
        let entry = format!("/cache/{}/{UUID}/lib", "0a".repeat(32));
        for text in [
            "at /home/me/execroot/_main/a.ml",
            "/tmp/sandbox/linux-sandbox/7/a.ml",
            "/home/me/base/external/a.ml",
            r"D:\bz\base\sandbox\1019\execroot\_main\a.obj",
            r"D:\\bz\\execroot\\_main\\a.obj",
            &entry,
            &entry.replace('/', r"\"),
        ] {
            let bytes = [b"\0\xff", text.as_bytes(), b"\0"].concat();
            assert!(names_build_path(&bytes, Some("/home/me/base/")), "{text}");
        }
    }

    #[test]
    fn passes_other_paths() {
        let hash = "0a".repeat(32);
        for text in [
            "",
            "/dx/root/pkg/a.ml",
            "execroot/_main",
            "/home/me/base2/a.ml",
            &format!("/cache/{hash}/lib"),
            &format!("/cache/{}/{UUID}/lib", hash.to_uppercase()),
            &format!("/cache/{hash}/{UUID}"),
        ] {
            assert!(
                !names_build_path(text.as_bytes(), Some("/home/me/base/")),
                "{text}"
            );
        }
    }

    #[test]
    fn the_output_base_is_above_the_execroot() {
        for (real, base) in [
            ("/home/me/base/execroot/_main/a", Some("/home/me/base/")),
            (r"\\?\D:\bz\base\execroot\_main\a", Some("/bz/base/")),
            (r"D:\bz\base\execroot\_main\a", Some("/bz/base/")),
            ("/home/me/a", None),
        ] {
            assert_eq!(output_base(real).as_deref(), base, "{real}");
        }
    }

    #[test]
    fn scans_directories_and_names_each_bad_file() {
        let scratch = tempdir("no-build-paths");
        write_file(scratch.path(), "docs/good", "fine");
        write_file(scratch.path(), "docs/deep/bad", "/x/execroot/y");
        assert_eq!(
            scan(&[scratch.path().join("docs")]).unwrap(),
            [scratch.path().join("docs").join("deep").join("bad")]
        );
    }

    #[test]
    fn nothing_to_scan_is_an_error() {
        let scratch = tempdir("no-build-paths-empty");
        let docs = scratch.path().join("docs");
        fs::create_dir_all(&docs).unwrap();
        assert_eq!(scan(&[docs]).unwrap_err(), "no output files to scan");
    }
}
