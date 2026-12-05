use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use dx_path::state;
use std::fs;
use std::io;

const VERSION: &str = "v2";

const INPUTS: [&str; 6] = [
    "MODULE.bazel",
    "MODULE.bazel.lock",
    ".bazelversion",
    ".bazelrc",
    "dx.toml",
    ".dx/pins",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    pub artifacts: Vec<PathBuf>,
    pub sources: Vec<PathBuf>,
    pub targets: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Check {
    Changed(Record),
    Missing,
    Same,
    SameFailed(String),
}

pub(crate) fn record(
    workspace: &Path,
    record: &Record,
    error: Option<&str>,
) -> io::Result<()> {
    let mut text = format!("{VERSION} {}\n", digest(workspace, record));
    match error {
        None => text.push_str("ok\n"),
        Some(message) => {
            let message_2 = message.replace(['\r', '\n'], " ");
            text.push_str("error ");
            text.push_str(&message_2);
            text.push('\n');
        }
    }
    text.push_str("targets");
    for target in &record.targets {
        text.push(' ');
        text.push_str(target);
    }
    text.push('\n');
    for artifact in &record.artifacts {
        text.push_str("artifact ");
        text.push_str(&artifact.to_string_lossy());
        text.push('\n');
    }
    for source in &record.sources {
        text.push_str("source ");
        text.push_str(&source.to_string_lossy());
        text.push('\n');
    }
    dx_atomic_fs::write_atomic(
        &state::sync_fingerprint_path(workspace),
        text.as_bytes(),
    )
}

pub(crate) fn check(workspace: &Path) -> Check {
    let Ok(text) = fs::read_to_string(state::sync_fingerprint_path(workspace)) else {
        return Check::Missing;
    };
    let mut lines = text.lines();
    let (Some(head), Some(status), Some(targets)) = (lines.next(), lines.next(), lines.next())
    else {
        return Check::Missing;
    };
    let Some(stored) = head
        .strip_prefix(VERSION)
        .and_then(|rest| rest.strip_prefix(' '))
    else {
        return Check::Missing;
    };
    let Some(targets_2) = targets.strip_prefix("targets") else {
        return Check::Missing;
    };
    let mut record = Record {
        artifacts: Vec::new(),
        sources: Vec::new(),
        targets: targets_2.split_whitespace().map(str::to_owned).collect(),
    };
    for line in lines {
        if let Some(path) = line.strip_prefix("artifact ") {
            record.artifacts.push(PathBuf::from(path));
        } else if let Some(path) = line.strip_prefix("source ") {
            record.sources.push(PathBuf::from(path));
        }
    }
    if stored != digest(workspace, &record) {
        return Check::Changed(record);
    }
    match status.strip_prefix("error ") {
        Some(message) => Check::SameFailed(message.to_owned()),
        None => Check::Same,
    }
}

fn digest(workspace: &Path, record: &Record) -> String {
    let mut buf = Vec::new();
    let mut field = |bytes: &[u8]| {
        buf.extend_from_slice(&u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_le_bytes());
        buf.extend_from_slice(bytes);
    };
    field(VERSION.as_bytes());
    field(dx_adopt::DX_VERSION.as_bytes());
    match dx_setup::read_current_pair(workspace).ok().flatten() {
        Some(pair) => field(dx_setup::setup_hex(&pair).as_bytes()),
        None => field(b"no setup"),
    }
    field(record.targets.join(" ").as_bytes());
    let inputs = INPUTS.iter().map(|rel| workspace.join(rel));
    let sources = record.sources.iter().flat_map(|rel| {
        let rel_2 = workspace.join(rel);
        let parent = rel_2.parent().map(Path::to_path_buf);
        [Some(rel_2), parent]
    });
    let mut paths: Vec<PathBuf> = inputs.chain(record.artifacts.iter().cloned()).collect();
    paths.extend(sources.flatten());
    paths.sort();
    paths.dedup();
    for path in paths {
        field(path.to_string_lossy().as_bytes());
        match stat(&path) {
            Some((len, mtime)) => {
                field(&len.to_le_bytes());
                field(&mtime.to_le_bytes());
            }
            None => field(b"absent"),
        }
    }
    dx_digest::to_hex(&dx_digest::blake3(&buf))
}

fn stat(path: &Path) -> Option<(u64, u128)> {
    let metadata = fs::metadata(path).ok()?;
    let mtime = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    Some((metadata.len(), mtime))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_path::state;
    use std::fs;
    use std::fs::File;
    use core::time::Duration;

    fn workspace() -> tempfile::TempDir {
        let temp = tempfile::tempdir().expect("temp");
        fs::create_dir_all(state::local_dir(temp.path())).expect("local");
        fs::write(temp.path().join("MODULE.bazel"), "module(name = \"w\")\n").expect("module");
        temp
    }

    fn artifact(temp: &tempfile::TempDir) -> Record {
        let path = temp.path().join("out.rs");
        fs::write(&path, "pub fn a() {}\n").expect("artifact");
        Record {
            artifacts: vec![path],
            sources: Vec::new(),
            targets: Vec::new(),
        }
    }

    #[test]
    fn missing_without_a_record() {
        let temp = workspace();
        assert_eq!(check(temp.path()), Check::Missing);
    }

    #[test]
    fn missing_for_an_unknown_version() {
        let temp = workspace();
        fs::write(
            state::sync_fingerprint_path(temp.path()),
            "v0 abc\nok\ntargets\n",
        )
        .expect("write");
        assert_eq!(check(temp.path()), Check::Missing);
    }

    #[test]
    fn same_until_an_artifact_changes() {
        let temp = workspace();
        let record = artifact(&temp);
        super::record(temp.path(), &record, None).expect("record");
        assert_eq!(check(temp.path()), Check::Same);
        fs::write(&record.artifacts[0], "pub fn a() {}\npub fn b() {}\n").expect("rewrite");
        assert_eq!(check(temp.path()), Check::Changed(record));
    }

    #[test]
    fn changed_when_an_input_changes() {
        let temp = workspace();
        let record = artifact(&temp);
        super::record(temp.path(), &record, None).expect("record");
        fs::write(temp.path().join("dx.toml"), "[scope]\n").expect("dx.toml");
        assert_eq!(check(temp.path()), Check::Changed(record));
    }

    #[test]
    fn same_failed_keeps_the_message_and_targets() {
        let temp = workspace();
        let record = Record {
            targets: vec!["//app:x".to_owned()],
            ..artifact(&temp)
        };
        super::record(temp.path(), &record, Some("codegen\nbroke")).expect("record");
        assert_eq!(
            check(temp.path()),
            Check::SameFailed("codegen broke".to_owned())
        );
        fs::remove_file(&record.artifacts[0]).expect("remove");
        assert_eq!(check(temp.path()), Check::Changed(record));
    }

    fn with_sources(temp: &tempfile::TempDir) -> Record {
        let package = temp.path().join("api");
        fs::create_dir_all(&package).expect("package");
        fs::write(package.join("BUILD.bazel"), "").expect("build");
        fs::write(package.join("a.proto"), "syntax = \"proto3\";\n").expect("proto");
        Record {
            sources: vec![
                PathBuf::from("api/BUILD.bazel"),
                PathBuf::from("api/a.proto"),
            ],
            ..artifact(temp)
        }
    }

    #[test]
    fn records_round_trip_artifacts_and_sources() {
        let temp = workspace();
        let record = with_sources(&temp);
        super::record(temp.path(), &record, None).expect("record");
        assert_eq!(check(temp.path()), Check::Same);
    }

    #[test]
    fn changed_when_a_source_is_edited() {
        let temp = workspace();
        let record = with_sources(&temp);
        super::record(temp.path(), &record, None).expect("record");
        let source = temp.path().join("api/a.proto");
        let before = fs::metadata(&source)
            .and_then(|metadata| metadata.modified())
            .expect("mtime");
        fs::write(&source, "syntax = \"proto2\";\n").expect("edit");
        File::options()
            .write(true)
            .open(&source)
            .and_then(|file| file.set_modified(before + Duration::from_secs(2)))
            .expect("set mtime");
        assert_eq!(check(temp.path()), Check::Changed(record));
    }

    #[test]
    fn changed_when_a_file_is_added_next_to_a_source() {
        let temp = workspace();
        let record = with_sources(&temp);
        super::record(temp.path(), &record, None).expect("record");
        fs::write(temp.path().join("api/b.proto"), "").expect("add");
        assert_eq!(check(temp.path()), Check::Changed(record));
    }

    #[test]
    fn changed_when_a_package_appears_under_a_recorded_directory() {
        let temp = workspace();
        let record = with_sources(&temp);
        super::record(temp.path(), &record, None).expect("record");
        fs::create_dir_all(temp.path().join("api/v2")).expect("new package");
        assert_eq!(check(temp.path()), Check::Changed(record));
    }
}
