use super::{MAVEN_CENTRAL_CLASSIFIERS, MAVEN_CHECKSUMS};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

pub(crate) fn maven_group_path(group: &str) -> String {
    group.replace('.', "/")
}

pub(crate) fn maven_coordinates_check(
    group: &str,
    artifact: &str,
    version: &str,
) -> io::Result<()> {
    let bad = |message: String| Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    if group.is_empty() {
        return bad("maven file repo: need a non-empty groupId".to_owned());
    }
    if artifact.is_empty() {
        return bad("maven file repo: need a non-empty artifactId".to_owned());
    }
    if version.is_empty() {
        return bad("maven file repo: need a non-empty version".to_owned());
    }
    let plain = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-');
    if !group.chars().all(plain) || group.split('.').any(str::is_empty) {
        return bad(format!(
            "maven file repo: invalid groupId '{group}': want non-empty [A-Za-z0-9_-] segments separated by single dots"
        ));
    }
    if !artifact.chars().all(plain) || artifact.chars().all(|ch| ch == '.') {
        return bad(format!(
            "maven file repo: invalid artifactId '{artifact}': want [A-Za-z0-9._-] that is not only dots"
        ));
    }
    if !version.chars().all(|ch| plain(ch) || ch == '+') || version.chars().all(|ch| ch == '.') {
        return bad(format!(
            "maven file repo: invalid version '{version}': want [A-Za-z0-9._+-] that is not only dots"
        ));
    }
    Ok(())
}

pub(crate) fn maven_central_completeness_error(classified: &[&str]) -> Option<String> {
    let missing: Vec<&str> = MAVEN_CENTRAL_CLASSIFIERS
        .into_iter()
        .filter(|ch| !classified.contains(ch))
        .collect();
    if missing.is_empty() {
        return None;
    }
    Some(format!(
        "maven_deploy: Central requires a -sources.jar and a -javadoc.jar; missing: {}; set the maven_deploy attrs (a jar holding only a README is accepted as a placeholder)",
        missing.join(", ")
    ))
}

pub(super) fn maven_classifiers_check(entries: &[(&str, &Path)]) -> io::Result<()> {
    let bad = |message: String| Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    let mut seen = HashSet::new();
    for classifier_row in entries {
        let (classifier, _) = *classifier_row;
        if classifier.is_empty()
            || !classifier
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
            || classifier.chars().all(|ch| ch == '.')
        {
            return bad(format!(
                "maven file repo: invalid classifier '{classifier}': want [A-Za-z0-9._-] that is not only dots"
            ));
        }
        if !seen.insert(classifier) {
            return bad(format!(
                "maven file repo: duplicate classifier '{classifier}'"
            ));
        }
    }
    Ok(())
}

pub(super) fn maven_reject_symlinks(
    outdir: &Path,
    rel: &Path,
    artifact: &str,
    version: &str,
    classifiers: &[&str],
) -> io::Result<()> {
    let mut current = outdir.to_path_buf();
    let check = |path: &Path| -> io::Result<()> {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.file_type().is_symlink() => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "maven file repo: {artifact}:{version}: refusing symlink at {}",
                    path.display()
                ),
            )),
            _ => Ok(()),
        }
    };
    for component in rel.components() {
        current.push(component);
        check(&current)?;
    }
    let mut bases = vec![
        format!("{artifact}-{version}.jar"),
        format!("{artifact}-{version}.pom"),
    ];
    for classifier in classifiers {
        bases.push(format!("{artifact}-{version}-{classifier}.jar"));
    }
    for base in bases {
        check(&current.join(&base))?;
        for suffix in MAVEN_CHECKSUMS.into_iter().chain(["asc"]) {
            check(&current.join(format!("{base}.{suffix}")))?;
        }
    }
    check(
        &current
            .parent()
            .unwrap_or(&current)
            .join("maven-metadata.xml"),
    )
}
