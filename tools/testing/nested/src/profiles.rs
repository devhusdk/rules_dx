use std::fs::{self, DirEntry};
use std::io::{Error, ErrorKind};
use std::path::Path;

const PREFIX: &str = "command-";

const SUFFIX: &str = ".profile.gz";

pub(crate) fn save(user_root: &Path, outputs: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let output_bases = match fs::read_dir(user_root) {
        Err(error) if error.kind() == ErrorKind::NotFound => return problems,
        listed => listed,
    };
    each(user_root, output_bases, &mut problems, |entry, failed| {
        if entry.file_type()?.is_dir() {
            let output_base = entry.path();
            let files = fs::read_dir(&output_base);
            each(&output_base, files, failed, |file, _| {
                save_profile(file, outputs)
            });
        }
        Ok(())
    });
    problems
}

fn each(
    dir: &Path,
    listed: Result<fs::ReadDir, Error>,
    problems: &mut Vec<String>,
    mut visit: impl FnMut(&DirEntry, &mut Vec<String>) -> Result<(), Error>,
) {
    let problem = |path: &Path, error: &Error| {
        format!(
            "nested bazel: cannot save the profiles of {}: {error}",
            path.display()
        )
    };
    match listed {
        Err(error) => problems.push(problem(dir, &error)),
        Ok(entries) => {
            for entry in entries {
                match entry {
                    Err(error) => problems.push(problem(dir, &error)),
                    Ok(found) => {
                        if let Err(error) = visit(&found, problems) {
                            problems.push(problem(&found.path(), &error));
                        }
                    }
                }
            }
        }
    }
}

fn save_profile(profile: &DirEntry, outputs: &Path) -> Result<(), Error> {
    let name = profile.file_name();
    if !name
        .to_str()
        .is_some_and(|text| text.starts_with(PREFIX) && text.ends_with(SUFFIX))
    {
        return Ok(());
    }
    let saved = outputs.join(&name);
    let size = profile.metadata()?.len();
    if !fs::metadata(&saved).is_ok_and(|copy| copy.is_file() && copy.len() == size) {
        let _bytes = fs::copy(profile.path(), &saved)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::save;
    use std::fs;

    #[test]
    fn a_profile_that_cannot_be_saved_is_reported_and_the_rest_are_saved() {
        let dir = dx_test_scratch::tempdir("nested-profiles-fail-");
        let user_root = dir.path().join("root");
        let outputs = dir.path().join("outputs");
        for name in ["1", "2", "3"] {
            let output_base = user_root.join(format!("base-{name}"));
            fs::create_dir_all(&output_base).expect("mkdir");
            fs::write(output_base.join(format!("command-{name}.profile.gz")), name).expect("write");
        }
        fs::create_dir_all(outputs.join("command-2.profile.gz")).expect("mkdir");
        let problems = save(&user_root, &outputs);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems.concat().contains("command-2.profile.gz"));
        for name in ["1", "3"] {
            let saved = outputs.join(format!("command-{name}.profile.gz"));
            assert_eq!(fs::read_to_string(saved).expect("read"), name);
        }
    }

    #[test]
    fn an_unreadable_user_root_is_reported_and_an_absent_one_is_not() {
        let dir = dx_test_scratch::tempdir("nested-profiles-root-");
        let user_root = dir.path().join("root");
        assert_eq!(save(&user_root, dir.path()), Vec::<String>::new());
        fs::write(&user_root, "a file").expect("write");
        let problems = save(&user_root, dir.path());
        assert_eq!(problems.len(), 1, "{problems:?}");
    }
}
