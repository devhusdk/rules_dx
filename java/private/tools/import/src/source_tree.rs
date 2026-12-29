use crate::projects::Project;
use dx_import::Unmoved;
use dx_lock::Error;
use std::fs;
use std::io;
use std::path::Path;

const TEST_SOURCES: [&str; 3] = ["src/test/java", "src/test/kotlin", "src/test/scala"];

const ENDINGS: [&str; 3] = ["java", "kt", "scala"];

const SOURCE_PATHS: [&str; 2] = ["\"src/main", "\"src/test"];

const NEXT: &str =
    "add the files it reads to `data` on its test target, or read them from the classpath";

pub(crate) fn notes(root: &Path, projects: &[Project]) -> Result<Vec<Unmoved>, Error> {
    let mut notes = Vec::new();
    for project in projects {
        let folder = project.file.rsplit_once('/').map(|(folder, _)| folder);
        for sources in TEST_SOURCES {
            let rel = folder.map_or_else(|| sources.to_owned(), |to| format!("{to}/{sources}"));
            scan(root, &rel, &mut notes)?;
        }
    }
    Ok(notes)
}

fn scan(root: &Path, rel: &str, notes: &mut Vec<Unmoved>) -> Result<(), Error> {
    let failed = |error: io::Error| Error::new(format!("{rel}: {error}"));
    let entries = match fs::read_dir(root.join(rel)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(failed(error)),
    };
    for entry in entries {
        let entry = entry.map_err(failed)?;
        let path = format!("{rel}/{}", entry.file_name().to_string_lossy());
        if entry.file_type().map_err(failed)?.is_dir() {
            scan(root, &path, notes)?;
        } else if let Some(line) =
            first_line(&entry.path()).map_err(|error| Error::new(format!("{path}: {error}")))?
        {
            notes.push(Unmoved {
                file: path,
                line: Some(line),
                next: NEXT.to_owned(),
                what: "reads the source tree by relative path, which a test cannot see".to_owned(),
            });
        }
    }
    Ok(())
}

fn first_line(file: &Path) -> io::Result<Option<u32>> {
    if !file
        .extension()
        .is_some_and(|ext| ENDINGS.iter().any(|ending| ext == *ending))
    {
        return Ok(None);
    }
    Ok((1..)
        .zip(String::from_utf8_lossy(&fs::read(file)?).lines())
        .find(|(_, line)| SOURCE_PATHS.iter().any(|path| line.contains(path)))
        .map(|(number, _)| number))
}
