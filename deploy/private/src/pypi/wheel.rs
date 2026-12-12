use super::error::{PairMismatch, PypiError};
use crate::archive::basename;
use crate::stage::copy_verified;
use core::fmt::Write as _;
use dx_atomic_fs::path_io;
use std::fs::File;
use std::path::{Path, PathBuf};

const NATIVE_SUFFIXES: &[&str] = &[".so", ".pyd", ".dylib"];
const BUILD_ONLY_SUFFIXES: &[&str] = &[".h", ".a", ".lib", ".obj", ".o", ".pdb"];

struct FilenameTags {
    abis: Vec<String>,
    platforms: Vec<String>,
    pythons: Vec<String>,
}

impl FilenameTags {
    fn abi_label(&self) -> String {
        self.abis.join(".")
    }

    fn check_metadata(&self, name: &str, metadata: &str) -> Result<(), PypiError> {
        let declared: Vec<&str> = metadata
            .lines()
            .filter_map(|line| line.strip_prefix("Tag:"))
            .map(str::trim)
            .collect();
        for python in &self.pythons {
            for abi in &self.abis {
                for platform in &self.platforms {
                    let tag = format!("{python}-{abi}-{platform}");
                    if !declared.contains(&tag.as_str()) {
                        return Err(PypiError::TagNotListed {
                            name: name.to_owned(),
                            tag,
                        });
                    }
                }
            }
        }
        let platform_any = self.platforms.iter().all(|platform| platform == "any");
        let purelib = metadata
            .lines()
            .filter_map(|line| line.strip_prefix("Root-Is-Purelib:"))
            .any(|value| value.trim().eq_ignore_ascii_case("true"));
        if !platform_any && purelib {
            return Err(PypiError::PurelibWithPlatform(name.to_owned()));
        }
        Ok(())
    }

    fn check_native(&self, name: &str, path: &str, lower: &str) -> Result<(), PypiError> {
        let abi = self.abi_label();
        let on = |needle: &str| {
            self.platforms
                .iter()
                .any(|platform| platform.contains(needle))
        };
        let wrong_platform = || PypiError::WrongPlatform {
            name: name.to_owned(),
            platforms: self.platforms.join("."),
            path: path.to_owned(),
        };
        if lower.rsplit_once('.').is_some_and(|(_, ext)| ext == "pyd") && on("linux") {
            return Err(wrong_platform());
        }
        if lower.rsplit_once('.').is_some_and(|(_, ext)| ext == "so")
            && self.platforms.iter().any(|part| part.starts_with("win"))
        {
            return Err(wrong_platform());
        }
        let wrong_abi = |built: String| PypiError::WrongAbi {
            name: name.to_owned(),
            abi: abi.clone(),
            path: path.to_owned(),
            built,
        };
        if let Some(built) = path_python_tag(lower) {
            if !self.abis.contains(&built) {
                return Err(wrong_abi(built));
            }
        } else if lower.contains(".abi3.") && !self.abis.iter().any(|tag| tag == "abi3") {
            return Err(wrong_abi("abi3".to_owned()));
        }
        Ok(())
    }

    fn parse(name: &str) -> Option<Self> {
        let stem = name.strip_suffix(".whl")?;
        let mut fields = stem.rsplit('-');
        let platform = fields.next()?;
        let abi = fields.next()?;
        let python = fields.next()?;
        let split = |field: &str| field.split('.').map(str::to_owned).collect();
        Some(Self {
            pythons: split(python),
            abis: split(abi),
            platforms: split(platform),
        })
    }
}

fn pypi_valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

pub(super) fn pypi_artifact_identity(base: &str) -> Result<(String, String), PypiError> {
    let (name, version) = if let Some(stem) = base.strip_suffix(".whl") {
        let parts: Vec<&str> = stem.split('-').collect();
        match parts.as_slice() {
            &[name, version, _, _, _] | &[name, version, _, _, _, _] => (name, version),
            _ => return Err(PypiError::InvalidWheelName(base.to_owned())),
        }
    } else if let Some(stem) = base.strip_suffix(".tar.gz") {
        stem.rsplit_once('-')
            .ok_or_else(|| PypiError::InvalidSdistName(base.to_owned()))?
    } else {
        return Err(PypiError::UnsupportedArtifact(base.to_owned()));
    };
    if !pypi_valid_name(name) || version.is_empty() {
        return Err(PypiError::InvalidIdentity(base.to_owned()));
    }
    Ok((dx_ecosystems::pep503_name(name), version.to_owned()))
}

fn pypi_check_wheel_contents(wheel: &Path) -> Result<(), PypiError> {
    let name = basename(wheel).map_err(PypiError::Basename)?;
    let file = File::open(wheel).map_err(|source| PypiError::OpenWheel {
        name: name.clone(),
        source,
    })?;
    let names = dx_archive::zip_names(file).map_err(|source| PypiError::NotZip {
        name: name.clone(),
        source,
    })?;
    let record_name = names
        .into_iter()
        .find(|entry| entry.ends_with(".dist-info/RECORD") && entry.matches('/').count() == 1)
        .ok_or_else(|| PypiError::NoRecord(name.clone()))?;
    let record = read_wheel_text(wheel, &name, &record_name)?;
    let none_any = name.ends_with("-none-any.whl");
    let tags = FilenameTags::parse(&name);
    let mut has_native = false;
    for line in record.lines() {
        let path = line.split(',').next().unwrap_or("");
        let lower = path.to_ascii_lowercase();
        let native = NATIVE_SUFFIXES.iter().any(|suffix| lower.ends_with(suffix));
        has_native |= native;
        if native && let Some(ref tags_inner) = tags {
            tags_inner.check_native(&name, path, &lower)?;
        }
        if none_any && NATIVE_SUFFIXES.iter().any(|suffix| lower.ends_with(suffix)) {
            return Err(PypiError::NativeInNoneAny {
                name,
                path: path.to_owned(),
            });
        }
        if BUILD_ONLY_SUFFIXES
            .iter()
            .any(|suffix| lower.ends_with(suffix))
        {
            return Err(PypiError::BuildOnlyFile {
                name,
                path: path.to_owned(),
            });
        }
    }
    if let Some(tags_next) = tags
        && (has_native || !tags_next.platforms.iter().all(|platform| platform == "any"))
    {
        let wheel_name = record_name.replace("RECORD", "WHEEL");
        let metadata = read_wheel_text(wheel, &name, &wheel_name)?;
        tags_next.check_metadata(&name, &metadata)?;
    }
    Ok(())
}

fn read_wheel_text(wheel: &Path, name: &str, member: &str) -> Result<String, PypiError> {
    let bytes = dx_archive::read_zip_member(wheel, member, 64 << 20)
        .map_err(|source| PypiError::ReadMember {
            member: member.to_owned(),
            name: name.to_owned(),
            source,
        })?
        .ok_or_else(|| PypiError::MissingMember {
            member: member.to_owned(),
            name: name.to_owned(),
        })?;
    String::from_utf8(bytes).map_err(|source| PypiError::MemberUtf8 {
        member: member.to_owned(),
        name: name.to_owned(),
        source,
    })
}

fn path_python_tag(lower: &str) -> Option<String> {
    let file = lower.rsplit('/').next()?;
    for marker in [".cpython-3", ".cp3"] {
        if let Some((_, rest)) = file.split_once(marker) {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if !digits.is_empty()
                && rest
                    .get(digits.len()..)
                    .is_some_and(|tail| tail.starts_with('-'))
            {
                return Some(format!("cp3{digits}"));
            }
        }
    }
    None
}

pub(super) fn pypi_check_pair(
    wheel_src: &Path,
    sdist_src: Option<&Path>,
) -> Result<(String, String), PypiError> {
    let wheel = basename(wheel_src).map_err(PypiError::Basename)?;
    let (project, version) = pypi_artifact_identity(&wheel)?;
    pypi_check_wheel_contents(wheel_src)?;
    if let Some(sdist_src_next) = sdist_src {
        let sdist = basename(sdist_src_next).map_err(PypiError::Basename)?;
        let (sdist_project, sdist_version) = pypi_artifact_identity(&sdist)?;
        if sdist_project != project || sdist_version != version {
            return Err(PypiError::PairMismatch(Box::new(PairMismatch {
                project,
                sdist,
                sdist_project,
                sdist_version,
                version,
                wheel,
            })));
        }
    }
    Ok((project, version))
}

pub(super) fn pypi_build_wheelhouse(
    wheel_src: &Path,
    sdist_src: Option<&Path>,
    outdir: &Path,
    dist_name: &str,
) -> Result<PathBuf, PypiError> {
    let (project, _) = pypi_check_pair(wheel_src, sdist_src)?;
    let house = outdir.join(format!("{dist_name}-wheelhouse"));
    path_io::create_dir_all(&house).map_err(PypiError::Wheelhouse)?;
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut sources: Vec<&Path> = vec![wheel_src];
    if let Some(sdist) = sdist_src {
        sources.push(sdist);
    }
    for src in sources {
        let base = basename(src).map_err(PypiError::Basename)?;
        let dest = house.join(&base);
        let digest = copy_verified(src, &dest).map_err(|source| PypiError::Copy {
            path: src.to_path_buf(),
            source,
        })?;
        entries.push((base, digest));
    }
    entries.sort();
    let index_dir = house.join("simple-index").join(&project);
    path_io::create_dir_all(&index_dir).map_err(PypiError::Wheelhouse)?;
    let mut body = String::from("<!DOCTYPE html>\n<html><body>\n");
    for base_row in &entries {
        let (ref base, ref digest) = *base_row;
        writeln!(
            body,
            "<a href=\"../../{base}#sha256={digest}\">{base}</a><br/>"
        )
        .unwrap_or_default();
    }
    body.push_str("</body></html>\n");
    path_io::write_scratch(&index_dir.join("index.html"), body.as_bytes())
        .map_err(PypiError::Wheelhouse)?;
    Ok(house)
}
