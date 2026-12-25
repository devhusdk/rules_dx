use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

pub const USAGE: &str = "--root DIR --files LIST_JSON";

#[derive(Debug, clap::Args)]
pub struct FileList {
    #[arg(long)]
    files: PathBuf,
    #[arg(long)]
    root: PathBuf,
}

impl FileList {
    pub fn read(&self, group: &str) -> Result<BTreeMap<String, Vec<u8>>, String> {
        let list = self.files.display();
        let mut groups: BTreeMap<String, Vec<String>> = fs::read(&self.files)
            .map_err(|err| err.to_string())
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|err| err.to_string()))
            .map_err(|err| format!("cannot read {list}: {err}"))?;
        groups
            .remove(group)
            .ok_or_else(|| format!("{list} has no list of {group}"))?
            .into_iter()
            .map(|name| {
                let mut path = self.root.clone();
                path.extend(name.split('/'));
                match fs::read(path) {
                    Ok(bytes) => Ok((name, bytes)),
                    Err(err) => Err(format!("cannot read {name}: {err}")),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::FileList;
    use std::fs;

    #[test]
    fn every_listed_file_is_read_and_any_other_list_is_an_error() {
        let dir = dx_test_scratch::tempdir("quality-file-list-");
        let root = dir.path().to_path_buf();
        fs::create_dir_all(root.join("a=b")).expect("dir");
        fs::write(root.join("a=b/[c] d=e.md"), "text").expect("file");
        let files = root.join("files.json");
        let list = FileList {
            files: files.clone(),
            root,
        };
        assert!(list.read("sources").is_err(), "no list file");
        for (text, want) in [
            (
                r#"{"other": ["gone"], "sources": ["a=b/[c] d=e.md"]}"#,
                Ok(vec!["a=b/[c] d=e.md"]),
            ),
            (r#"{"sources": []}"#, Ok(vec![])),
            (r#"{"sources": ["a=b/gone"]}"#, Err("cannot read a=b/gone")),
            (r#"{"other": []}"#, Err("has no list of sources")),
            ("{", Err("files.json: ")),
        ] {
            fs::write(&files, text).expect("list");
            match (list.read("sources"), want) {
                (Ok(found), Ok(names)) => {
                    assert!(found.keys().eq(names), "{text}: {found:?}");
                    assert!(found.values().all(|bytes| bytes == b"text"), "{text}");
                }
                (Err(error), Err(part)) => assert!(error.contains(part), "{text}: {error}"),
                (found, _) => panic!("{text}: {found:?}"),
            }
        }
    }
}
