use super::coordinates::{
    maven_classifiers_check, maven_coordinates_check, maven_group_path, maven_reject_symlinks,
};
use super::pom::maven_pom_metadata_error;
use super::signing::{MavenSigner, maven_sign_detached};
use super::{MAVEN_CENTRAL_CLASSIFIERS, MAVEN_CHECKSUMS};
use crate::{copy_verified, zip_archive};
use core::iter;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) struct MavenFiles<'input> {
    pub(crate) classified: &'input [(&'input str, &'input Path)],
    pub(crate) jar: &'input Path,
    pub(crate) pom: &'input Path,
}

pub(crate) fn maven_checksums(bytes: &[u8]) -> [(&'static str, String); 4] {
    use sha1::Digest as _;
    let [md5_name, sha1_name, sha256_name, sha512_name] = MAVEN_CHECKSUMS;
    [
        (md5_name, format!("{:x}", md5::Md5::digest(bytes))),
        (sha1_name, format!("{:x}", sha1::Sha1::digest(bytes))),
        (sha256_name, dx_digest::sha256_hex(bytes)),
        (sha512_name, dx_digest::sha512_hex(bytes)),
    ]
}

pub(crate) fn maven_build_file_repo(
    files: &MavenFiles<'_>,
    outdir: &Path,
    group: &str,
    artifact: &str,
    version: &str,
    signer: Option<&MavenSigner>,
) -> io::Result<PathBuf> {
    maven_coordinates_check(group, artifact, version)?;
    maven_classifiers_check(files.classified)?;
    let mut all_classifiers: Vec<&str> = files.classified.iter().map(|pair| pair.0).collect();
    for known in MAVEN_CENTRAL_CLASSIFIERS {
        if !all_classifiers.contains(&known) {
            all_classifiers.push(known);
        }
    }
    let (jar_src, pom_src) = (files.jar, files.pom);
    let rel = PathBuf::from(format!("{artifact}-repo"))
        .join(maven_group_path(group))
        .join(artifact)
        .join(version);
    maven_reject_symlinks(outdir, &rel, artifact, version, &all_classifiers)?;
    let pom_bytes = fs::read(pom_src)?;
    if let Some(error) = maven_pom_metadata_error(&pom_bytes, group, artifact, version) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("maven file repo: {artifact}:{version}: {error}"),
        ));
    }
    let house = outdir.join(format!("{artifact}-repo"));
    let dest_dir = house
        .join(maven_group_path(group))
        .join(artifact)
        .join(version);
    fs::create_dir_all(&dest_dir)?;
    let jar_base = format!("{artifact}-{version}.jar");
    let pom_base = format!("{artifact}-{version}.pom");
    for known in MAVEN_CENTRAL_CLASSIFIERS {
        if files.classified.iter().any(|pair| pair.0 == known) {
            continue;
        }
        let base = format!("{artifact}-{version}-{known}.jar");
        for name in iter::once(base.clone()).chain(
            MAVEN_CHECKSUMS
                .into_iter()
                .chain(["asc"])
                .map(|suffix| format!("{base}.{suffix}")),
        ) {
            let stale = dest_dir.join(name);
            if stale.is_file() {
                fs::remove_file(&stale)?;
            }
        }
    }
    let mut staged = vec![(jar_src, jar_base), (pom_src, pom_base)];
    for classifier_row in files.classified {
        let (classifier, src) = *classifier_row;
        staged.push((src, format!("{artifact}-{version}-{classifier}.jar")));
    }
    for (src, base) in staged {
        let dest = dest_dir.join(&base);
        drop(copy_verified(src, &dest)?);
        let bytes = fs::read(&dest)?;
        for (suffix, digest) in maven_checksums(&bytes) {
            fs::write(dest_dir.join(format!("{base}.{suffix}")), digest.as_bytes())?;
        }
        let asc = dest_dir.join(format!("{base}.asc"));
        match signer {
            Some(signer_next) => {
                let out = maven_sign_detached(signer_next, &dest)?;
                signer_next
                    .verify(&bytes, &fs::read_to_string(&out)?)
                    .map_err(|error| io::Error::other(format!("{error}: {}", out.display())))?;
            }
            None if asc.is_file() => fs::remove_file(&asc)?,
            None => {}
        }
    }
    let metadata_dir = house.join(maven_group_path(group)).join(artifact);
    fs::create_dir_all(&metadata_dir)?;
    let metadata = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<metadata>\n  <groupId>{group}</groupId>\n  <artifactId>{artifact}</artifactId>\n  <version>{version}</version>\n  <versioning>\n    <latest>{version}</latest>\n    <release>{version}</release>\n    <versions>\n      <version>{version}</version>\n    </versions>\n  </versioning>\n</metadata>\n"
    );
    fs::write(metadata_dir.join("maven-metadata.xml"), metadata.as_bytes())?;
    Ok(house)
}

fn maven_bundle_walk(dir: &Path, rel: &str, out: &mut Vec<(String, Vec<u8>)>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry_checked = entry?;
        let name = entry_checked.file_name().to_string_lossy().into_owned();
        let path = format!("{rel}{name}");
        let kind = entry_checked.file_type()?;
        if kind.is_dir() {
            maven_bundle_walk(&entry_checked.path(), &format!("{path}/"), out)?;
        } else if entry_checked.metadata()?.is_file() && name != "maven-metadata.xml" {
            out.push((path, fs::read(entry_checked.path())?));
        }
    }
    Ok(())
}

pub(crate) fn maven_bundle_zip(house: &Path) -> io::Result<Vec<u8>> {
    let mut files = Vec::new();
    maven_bundle_walk(house, "", &mut files)?;
    files.sort();
    let members: Vec<(&str, &[u8], u32)> = files
        .iter()
        .map(|name_row| {
            let (ref name, ref bytes) = *name_row;
            (name.as_str(), bytes.as_slice(), 0o644)
        })
        .collect();
    zip_archive(&members)
}
