use crate::Env;
use crate::archive::{OciCompression, oci_compression, zstd_multi_frame_reader};
use crate::http;
use crate::oci_scan::{OciChecks, ScanMode, run_trivy, scan_and_report};
use crate::registry;
use crate::run::{DeployRun, OwnerGate, deploy_build_mode, tree_bytes};
use crate::signing::{
    CosignError, CosignPin, SignIdentity, SignMode, image_steps, plan_identity, sign_image,
    write_docker_config,
};
use alloc::collections::BTreeMap;
use core::error;
use core::fmt::{self, Display};
use dx_atomic_fs::commit;
use dx_atomic_fs::commit::TreeSwap;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_host_env::Arch;
use dx_path::host::Os;
use flate2::read::MultiGzDecoder;
use std::collections::HashMap;
use std::collections::HashSet;
use std::fs;
use std::fs::File;
use std::io::{self, Read, Write as _};
use std::path::Component;
use std::path::{Path, PathBuf};

const OCI_LINK_HOPS: usize = 40;

const OCI_ARCHIVE_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 20,
    max_entry_bytes: u64::MAX,
    max_total_bytes: u64::MAX,
};

const OCI_INDEX_DEPTH: usize = 8;

const OCI_INDEX_TYPES: [&str; 2] = [
    "application/vnd.oci.image.index.v1+json",
    "application/vnd.docker.distribution.manifest.list.v2+json",
];

const OCI_MANIFEST_TYPES: [&str; 2] = [
    "application/vnd.oci.image.manifest.v1+json",
    "application/vnd.docker.distribution.manifest.v2+json",
];

const OCI_LAYER_TYPES: [&str; 5] = [
    "application/vnd.oci.image.layer.v1.tar",
    "application/vnd.oci.image.layer.v1.tar+gzip",
    "application/vnd.oci.image.layer.v1.tar+zstd",
    "application/vnd.docker.image.rootfs.diff.tar.gzip",
    "application/vnd.docker.image.rootfs.diff.tar",
];

pub(crate) const OCI_GATE: OwnerGate = OwnerGate {
    tool: "oci_deploy",
    action: "push",
    credentials: &["OCI_API_USER", "OCI_API_TOKEN"],
    approved: "OCI_PUBLISH_APPROVED",
};

#[derive(Debug)]
pub(crate) enum OciError {
    DockerConfigDir(io::Error),
    Layout(io::Error),
    NoConfigDigest,
    NoManifestDigest,
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    Push(registry::RegistryError),
    Read(PathIoError),
    Sign(CosignError),
}

impl Display for OciError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Layout(ref source) => write!(f, "{source}"),
            Self::Read(ref source) => write!(f, "oci layout: {source}"),
            Self::Parse {
                ref path,
                ref source,
            } => {
                write!(f, "oci layout: malformed {}: {source}", path.display())
            }
            Self::NoManifestDigest => f.write_str("oci layout: index.json has no manifest digest"),
            Self::NoConfigDigest => f.write_str("oci layout: manifest has no config digest"),
            Self::Push(ref source) => write!(f, "{source}"),
            Self::DockerConfigDir(ref source) => {
                write!(f, "signing: cannot create a DOCKER_CONFIG dir: {source}")
            }
            Self::Sign(ref source) => write!(f, "{source}"),
        }
    }
}

impl error::Error for OciError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::DockerConfigDir(ref source) | Self::Layout(ref source) => Some(source),
            Self::Parse { ref source, .. } => Some(source),
            Self::Push(ref source) => Some(source),
            Self::Read(ref source) => Some(source),
            Self::Sign(ref source) => Some(source),
            Self::NoConfigDigest | Self::NoManifestDigest => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OciLayer {
    pub diff_id: String,
    pub digest: String,
    pub media_type: &'static str,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OciArchive {
    pub config: Vec<u8>,
    pub config_digest: String,
    pub layers: Vec<OciLayer>,
}

#[derive(Clone, Copy)]
enum OciSource<'src> {
    Archive(&'src Path),
    Dir(&'src Path),
}

impl<'src> OciSource<'src> {
    fn new(image: &'src Path) -> Self {
        if image.is_dir() {
            OciSource::Dir(image)
        } else {
            OciSource::Archive(image)
        }
    }
}

enum OciLink {
    Hard(String),
    Symbolic(String),
}

struct OciTee<'copy, R> {
    copy: Option<&'copy mut File>,
    hash: dx_digest::Sha256Writer,
    inner: R,
    size: u64,
}

impl<R: Read> Read for OciTee<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        let chunk = buf
            .get(..read)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "read past the buffer"))?;
        self.hash.write_all(chunk)?;
        if let Some(copy) = self.copy.as_mut() {
            copy.write_all(chunk)?;
        }
        self.size = self
            .size
            .saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
        Ok(read)
    }
}

type OciLinks = HashMap<String, OciLink>;

struct OciScan {
    index_json: Option<Vec<u8>>,
    links: OciLinks,
    manifest_json: Option<Vec<u8>>,
}

struct OciPlan {
    config: String,
    config_digest: Option<String>,
    config_label: String,
    layer_digests: Option<Vec<String>>,
    layer_labels: Vec<String>,
    layers: Vec<String>,
}

pub(crate) struct OciLayout {
    pub(crate) architecture: String,
    pub(crate) layers: Vec<PathBuf>,
}

impl OciLayout {
    pub(crate) fn read(layout: &Path) -> io::Result<Self> {
        let plan = oci_plan(OciSource::Dir(layout), None)?;
        let member = |name: &str| {
            oci_dir_member(layout, name)
                .ok_or_else(|| oci_invalid(format!("image member '{name}' escapes the layout")))
        };
        let config: serde_json::Value =
            serde_json::from_slice(&fs::read(member(&plan.config)?)?)
                .map_err(|error| oci_invalid(format!("malformed image config: {error}")))?;
        let architecture = config
            .get("architecture")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| oci_invalid("malformed image config: missing architecture"))?
            .to_owned();
        let layers = plan
            .layers
            .iter()
            .map(|layer| member(layer))
            .collect::<io::Result<_>>()?;
        Ok(Self {
            architecture,
            layers,
        })
    }
}

pub(crate) struct OciTarget<'src> {
    pub(crate) platform: &'src str,
    pub(crate) registry: &'src str,
    pub(crate) repository: &'src str,
    pub(crate) tag: &'src str,
}

struct OciPush<'push> {
    creds: registry::Credentials<'push>,
    platform: &'push str,
    registry: &'push str,
    repository: &'push str,
    sign: Option<OciSign<'push>>,
    tag: &'push str,
}

#[derive(Clone, Copy)]
struct OciSign<'sign> {
    identity: &'sign SignIdentity,
    pin: CosignPin<'sign>,
    sbom: Option<&'sign Path>,
}

fn oci_layout_json(path: &Path) -> Result<serde_json::Value, OciError> {
    let bytes = path_io::read(path).map_err(OciError::Read)?;
    serde_json::from_slice(&bytes).map_err(|source| OciError::Parse {
        path: path.to_path_buf(),
        source,
    })
}

fn oci_check_source(image: &Path, platform: &str) -> io::Result<(&'static str, &'static str)> {
    let os = Os::Linux;
    let Some(arch) = [Arch::X86_64, Arch::Arm64]
        .into_iter()
        .find(|arch| platform == format!("{}/{}", os.as_str(), arch.oci()))
    else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("oci image: want platform linux/amd64 or linux/arm64, got '{platform}'"),
        ));
    };
    let src_str = image.to_string_lossy();
    if !(src_str.ends_with(".tar") || src_str.ends_with(".tar.gz") || image.is_dir()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "oci image: want a .tar or .tar.gz archive or an OCI layout directory, got '{src_str}'"
            ),
        ));
    }
    Ok((os.as_str(), arch.oci()))
}

pub(crate) fn oci_build_layout(
    image_tar_src: &Path,
    outdir: &Path,
    registry: &str,
    repository: &str,
    tag: &str,
    platform: &str,
) -> io::Result<PathBuf> {
    let (os, architecture) = oci_check_source(image_tar_src, platform)?;
    if registry.is_empty() || registry.contains("://") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("oci layout: want a registry host, got '{registry}'"),
        ));
    }
    if repository.is_empty() || repository.starts_with('/') || repository.ends_with('/') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("oci layout: want a repository path, got '{repository}'"),
        ));
    }
    if tag.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "oci layout: want a non-empty tag",
        ));
    }
    let base = repository.rsplit('/').next().unwrap_or(repository);
    let layout = outdir.join(format!("{base}-oci-layout"));
    let staging = outdir.join(format!("{base}-oci-layout.tmp"));
    let prev = outdir.join(format!("{base}-oci-layout.prev"));
    let swap = TreeSwap {
        current: layout.clone(),
        retired: prev.clone(),
        stage: staging.clone(),
    };
    commit::recover_tree_swap(&swap).map_err(io::Error::other)?;
    for stale in [&staging, &prev] {
        dx_tool_sys::fs::remove_tree(stale)?;
    }
    let reference = format!("{registry}/{repository}:{tag}");
    let staged = oci_stage_layout(image_tar_src, &staging, &reference, os, architecture)
        .and_then(|()| commit::publish_tree_swap(&swap).map_err(io::Error::other));
    if let Err(error) = staged {
        dx_atomic_fs::discard_dir(&staging);
        return Err(error);
    }
    Ok(layout)
}

pub(crate) fn archive_oci_layout(
    image: &Path,
    platform: &str,
    reference: &str,
    dst: &Path,
) -> io::Result<()> {
    let (os, architecture) = oci_check_source(image, platform)?;
    oci_stage_layout(image, dst, reference, os, architecture)
}

fn oci_check_config(archive: &OciArchive, os: &str, architecture: &str) -> io::Result<()> {
    let config: serde_json::Value = serde_json::from_slice(&archive.config).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("oci image: malformed image config: {error}"),
        )
    })?;
    let found_os = config
        .get("os")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let found_architecture = config
        .get("architecture")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if found_os != os || found_architecture != architecture {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "oci image: image config is '{found_os}/{found_architecture}', want platform '{os}/{architecture}'"
            ),
        ));
    }
    Ok(())
}

fn oci_stage_layout(
    image: &Path,
    staging: &Path,
    reference: &str,
    os: &str,
    architecture: &str,
) -> io::Result<()> {
    let blobs = staging.join("blobs").join("sha256");
    fs::create_dir_all(&blobs)?;
    let archive =
        oci_read_archive(image, Some(&blobs), Some((os, architecture))).map_err(|error| {
            io::Error::new(io::ErrorKind::InvalidData, format!("oci layout: {error}"))
        })?;
    oci_check_config(&archive, os, architecture)?;
    fs::write(
        blobs.join(archive.config_digest.trim_start_matches("sha256:")),
        &archive.config,
    )?;
    let layers: Vec<serde_json::Value> = archive
        .layers
        .iter()
        .map(|layer| {
            serde_json::json!({
                "digest": layer.digest,
                "mediaType": layer.media_type,
                "size": layer.size,
            })
        })
        .collect();
    let manifest_bytes = serde_json::to_string(&serde_json::json!({
        "config": {
            "digest": archive.config_digest,
            "mediaType": "application/vnd.oci.image.config.v1+json",
            "size": archive.config.len(),
        },
        "layers": layers,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "schemaVersion": 2i32,
    }))?;
    let manifest_digest = format!(
        "sha256:{}",
        dx_digest::sha256_hex(manifest_bytes.as_bytes())
    );
    fs::write(
        blobs.join(manifest_digest.replace("sha256:", "")),
        manifest_bytes.as_bytes(),
    )?;
    let index_body = serde_json::to_string(&serde_json::json!({
        "manifests": [{
            "annotations": {"org.opencontainers.image.ref.name": reference},
            "digest": manifest_digest,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "size": manifest_bytes.len(),
        }],
        "mediaType": "application/vnd.oci.image.index.v1+json",
        "schemaVersion": 2i32,
    }))?;
    fs::write(staging.join("index.json"), index_body.as_bytes())?;
    fs::write(
        staging.join("oci-layout"),
        b"{\"imageLayoutVersion\":\"1.0.0\"}\n",
    )?;
    Ok(())
}

fn oci_invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn oci_malformed(error: impl Display) -> io::Error {
    oci_invalid(format!("malformed image archive: {error}"))
}

fn read_prefix(reader: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match buf
            .get_mut(filled..)
            .map_or(Ok(0), |rest| reader.read(rest))
        {
            Ok(0) => break,
            Ok(read) => filled = filled.saturating_add(read),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

fn oci_open_archive(image: &Path) -> io::Result<Box<dyn Read>> {
    use std::io::Seek as _;
    let opened =
        |error: io::Error| io::Error::new(error.kind(), format!("{}: {error}", image.display()));
    let mut file = File::open(image).map_err(opened)?;
    let mut magic = [0u8; 4];
    let got = read_prefix(&mut file, &mut magic).map_err(opened)?;
    let _unused425 = file.seek(io::SeekFrom::Start(0)).map_err(opened)?;
    let buffered = io::BufReader::new(file);
    let reader: Box<dyn Read> = match oci_compression(magic.get(..got).unwrap_or_default()) {
        OciCompression::Gzip => Box::new(MultiGzDecoder::new(buffered)),
        OciCompression::Zstd => {
            return Err(oci_invalid(format!(
                "{}: unsupported image archive compression zstd; want .tar or .tar.gz",
                image.display()
            )));
        }
        OciCompression::None => Box::new(buffered),
    };
    Ok(reader)
}

fn oci_visit_archive(
    image: &Path,
    mut visit: impl FnMut(&dx_archive::Entry<'_>, &mut dyn Read) -> io::Result<()>,
) -> io::Result<()> {
    let mut failed = None;
    let walk = dx_archive::visit_tar_entries(
        oci_open_archive(image)?,
        OCI_ARCHIVE_LIMITS,
        |entry, body| {
            visit(entry, body).map_err(|error| {
                failed = Some(error);
                io::Error::other("image archive visit stopped")
            })
        },
    );
    match (failed, walk) {
        (Some(error), _) => Err(error),
        (None, finished) => finished.map_err(oci_malformed),
    }
}

fn oci_dir_member(root: &Path, name: &str) -> Option<PathBuf> {
    let mut path = root.to_path_buf();
    for segment in name.split('/') {
        if segment.contains('\\') || segment.contains(':') {
            return None;
        }
        let mut components = Path::new(segment).components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(part)), None) => path.push(part),
            _ => return None,
        }
    }
    Some(path)
}

fn oci_dir_open(root: &Path, name: &str) -> io::Result<Option<File>> {
    let Some(path) = oci_dir_member(root, name) else {
        return Ok(None);
    };
    match fs::metadata(&path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(io::Error::new(
                error.kind(),
                format!("{}: {error}", path.display()),
            ));
        }
    }
    File::open(&path)
        .map(Some)
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))
}

fn oci_each_member(
    source: OciSource<'_>,
    names: &[&str],
    mut visit: impl FnMut(&str, &mut dyn Read) -> io::Result<()>,
) -> io::Result<()> {
    match source {
        OciSource::Archive(image) => {
            oci_visit_archive(image, |entry, body| {
                if entry.kind == dx_archive::EntryKind::File && names.contains(&entry.name) {
                    visit(entry.name, body)?;
                }
                Ok(())
            })?;
        }
        OciSource::Dir(root) => {
            let mut seen = HashSet::new();
            for name in names {
                if !seen.insert(*name) {
                    continue;
                }
                if let Some(file) = oci_dir_open(root, name)? {
                    visit(name, &mut io::BufReader::new(file))?;
                }
            }
        }
    }
    Ok(())
}

fn oci_member_path(base: &str, path: &str) -> Option<String> {
    dx_path_core::join_relative(base, path).filter(|member| !member.is_empty())
}

fn oci_resolve(links: &OciLinks, name: &str) -> io::Result<String> {
    let mut current = name.to_owned();
    for _ in 0..OCI_LINK_HOPS {
        let next = match links.get(&current) {
            None => return Ok(current),
            Some(OciLink::Symbolic(target)) => {
                let parent = current.rsplit_once('/').map_or("", |(dir, _)| dir);
                oci_member_path(parent, target)
            }
            Some(OciLink::Hard(target)) => oci_member_path("", target),
        };
        current = next.ok_or_else(|| {
            oci_invalid(format!("image archive link '{name}' escapes the archive"))
        })?;
    }
    Err(oci_invalid(format!(
        "image archive link '{name}' does not resolve"
    )))
}

fn oci_read_layer(reader: impl Read, name: &str, copy: Option<&mut File>) -> io::Result<OciLayer> {
    let mut tee = OciTee {
        inner: reader,
        hash: dx_digest::Sha256Writer::new(),
        size: 0,
        copy,
    };
    let mut magic = [0u8; 4];
    let got = read_prefix(&mut tee, &mut magic)?;
    let prefix = magic.get(..got).unwrap_or_default();
    let compression = oci_compression(prefix);
    let head = io::Cursor::new(prefix.to_vec());
    let diff_id = match compression {
        OciCompression::Gzip => dx_digest::sha256_reader_hex(MultiGzDecoder::new(
            head.chain(&mut tee),
        ))
        .map_err(|error| {
            oci_invalid(format!(
                "image archive layer '{name}' is not valid gzip: {error}"
            ))
        })?,
        OciCompression::Zstd => dx_digest::sha256_reader_hex(zstd_multi_frame_reader(
            io::BufReader::new(head.chain(&mut tee)),
        ))
        .map_err(|error| {
            oci_invalid(format!(
                "image archive layer '{name}' is not valid zstd: {error}"
            ))
        })?,
        OciCompression::None => dx_digest::sha256_reader_hex(head.chain(&mut tee))?,
    };
    let _unused603 = io::copy(&mut tee, &mut io::sink())?;
    Ok(OciLayer {
        digest: format!("sha256:{}", tee.hash.finish_hex()),
        size: tee.size,
        media_type: match compression {
            OciCompression::Gzip => "application/vnd.oci.image.layer.v1.tar+gzip",
            OciCompression::Zstd => "application/vnd.oci.image.layer.v1.tar+zstd",
            OciCompression::None => "application/vnd.oci.image.layer.v1.tar",
        },
        diff_id: format!("sha256:{diff_id}"),
    })
}

fn oci_scan(source: OciSource<'_>) -> io::Result<OciScan> {
    let mut scan = OciScan {
        links: OciLinks::new(),
        manifest_json: None,
        index_json: None,
    };
    let image = match source {
        OciSource::Archive(image) => image,
        OciSource::Dir(_) => {
            oci_each_member(source, &["manifest.json", "index.json"], |name, reader| {
                let mut body = Vec::new();
                let _unused627 = reader.read_to_end(&mut body).map_err(oci_malformed)?;
                if name == "manifest.json" {
                    scan.manifest_json = Some(body);
                } else {
                    scan.index_json = Some(body);
                }
                Ok(())
            })?;
            return Ok(scan);
        }
    };
    oci_visit_archive(image, |entry, body| {
        let name = entry.name;
        let target = entry.link_target.unwrap_or_default().to_owned();
        match entry.kind {
            dx_archive::EntryKind::Symlink => {
                drop(
                    scan.links
                        .insert(name.to_owned(), OciLink::Symbolic(target)),
                );
            }
            dx_archive::EntryKind::HardLink => {
                drop(scan.links.insert(name.to_owned(), OciLink::Hard(target)));
            }
            dx_archive::EntryKind::File if name == "manifest.json" || name == "index.json" => {
                let mut bytes = Vec::new();
                let _unused653 = body.read_to_end(&mut bytes).map_err(oci_malformed)?;
                if name == "manifest.json" {
                    scan.manifest_json = Some(bytes);
                } else {
                    scan.index_json = Some(bytes);
                }
            }
            dx_archive::EntryKind::File
            | dx_archive::EntryKind::Dir
            | dx_archive::EntryKind::Other => {}
        }
        Ok(())
    })?;
    Ok(scan)
}

fn oci_read_members(
    source: OciSource<'_>,
    links: &OciLinks,
    names: &[String],
) -> io::Result<HashMap<String, Vec<u8>>> {
    let mut wanted: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for name in names {
        wanted
            .entry(oci_resolve(links, name)?)
            .or_default()
            .push(name);
    }
    let member_names: Vec<String> = wanted.keys().cloned().collect();
    let members: Vec<&str> = member_names.iter().map(String::as_str).collect();
    let mut found = HashMap::new();
    oci_each_member(source, &members, |name, reader| {
        let Some(requested) = wanted.remove(name) else {
            return Ok(());
        };
        let mut body = Vec::new();
        let _unused690 = reader.read_to_end(&mut body).map_err(oci_malformed)?;
        for requested_name in requested {
            drop(found.insert(requested_name.to_owned(), body.clone()));
        }
        Ok(())
    })?;
    Ok(found)
}

fn oci_docker_plan(manifest: &[u8], links: &OciLinks) -> io::Result<OciPlan> {
    let parsed: serde_json::Value = serde_json::from_slice(manifest)
        .map_err(|error| oci_invalid(format!("malformed manifest.json: {error}")))?;
    let images = parsed
        .as_array()
        .ok_or_else(|| oci_invalid("malformed manifest.json: want an array"))?;
    let [image] = images.as_slice() else {
        return Err(oci_invalid(format!(
            "image archive holds {} images; want exactly one",
            images.len()
        )));
    };
    let config_name = image
        .get("Config")
        .and_then(|value| value.as_str())
        .ok_or_else(|| oci_invalid("malformed manifest.json: missing Config"))?;
    let layer_names: Vec<&str> = image
        .get("Layers")
        .and_then(|value| value.as_array())
        .map(|layers| layers.iter().filter_map(|layer| layer.as_str()).collect())
        .unwrap_or_default();
    if layer_names.is_empty() {
        return Err(oci_invalid("malformed manifest.json: missing Layers"));
    }
    let member = |path: &str| {
        let name = oci_member_path("", path).ok_or_else(|| {
            oci_invalid(format!(
                "malformed manifest.json: path '{path}' escapes the archive"
            ))
        })?;
        oci_resolve(links, &name)
    };
    let config = member(config_name)?;
    let layers = layer_names
        .iter()
        .map(|layer| member(layer))
        .collect::<io::Result<Vec<String>>>()?;
    Ok(OciPlan {
        config,
        config_label: config_name.trim_start_matches("./").to_owned(),
        layers,
        layer_labels: layer_names.iter().map(|name| (*name).to_owned()).collect(),
        config_digest: None,
        layer_digests: None,
    })
}

fn oci_blob_member(digest: &str) -> io::Result<String> {
    match digest.strip_prefix("sha256:") {
        Some(hex)
            if hex.len() == 64
                && hex
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) =>
        {
            Ok(format!("blobs/sha256/{hex}"))
        }
        _ => Err(oci_invalid(format!(
            "image archive digest '{digest}' is not a sha256 digest"
        ))),
    }
}

fn oci_read_descriptors(
    source: OciSource<'_>,
    links: &OciLinks,
    descriptors: &[serde_json::Value],
) -> io::Result<Vec<Vec<u8>>> {
    let digests: Vec<&str> = descriptors
        .iter()
        .map(|descriptor| descriptor["digest"].as_str().unwrap_or(""))
        .collect();
    let names = digests
        .iter()
        .map(|digest| oci_blob_member(digest))
        .collect::<io::Result<Vec<String>>>()?;
    let mut bodies = oci_read_members(source, links, &names)?;
    let mut read = Vec::with_capacity(names.len());
    for (position, (name, digest)) in names.iter().zip(&digests).enumerate() {
        let body = if names
            .get(position.saturating_add(1)..)
            .is_some_and(|rest| rest.contains(name))
        {
            bodies.get(name).cloned()
        } else {
            bodies.remove(name)
        }
        .ok_or_else(|| oci_invalid(format!("image archive is missing its blob '{digest}'")))?;
        if format!("sha256:{}", dx_digest::sha256_hex(&body)) != *digest {
            return Err(oci_invalid(format!(
                "image archive blob '{digest}' does not match its digest"
            )));
        }
        read.push(body);
    }
    Ok(read)
}

fn oci_dedupe_by_digest(descriptors: &mut Vec<serde_json::Value>) {
    let mut seen = HashSet::new();
    descriptors.retain(|descriptor| {
        descriptor["digest"]
            .as_str()
            .is_none_or(|digest| seen.insert(digest.to_owned()))
    });
}

fn oci_index_image(
    source: OciSource<'_>,
    index: &[u8],
    links: &OciLinks,
    target: Option<(&str, &str)>,
) -> io::Result<Vec<serde_json::Value>> {
    let parsed: serde_json::Value = serde_json::from_slice(index)
        .map_err(|error| oci_invalid(format!("malformed index.json: {error}")))?;
    let mut level = parsed
        .get("manifests")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .ok_or_else(|| oci_invalid("malformed index.json: want a manifests array"))?;
    let mut images: Vec<serde_json::Value> = Vec::new();
    let mut depth = 0usize;
    loop {
        let mut nested: Vec<serde_json::Value> = Vec::new();
        for descriptor in level {
            if descriptor
                .pointer("/annotations/vnd.docker.reference.type")
                .and_then(serde_json::Value::as_str)
                == Some("attestation-manifest")
            {
                continue;
            }
            let media_type = descriptor
                .get("mediaType")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if OCI_INDEX_TYPES.contains(&media_type) {
                nested.push(descriptor);
            } else if OCI_MANIFEST_TYPES.contains(&media_type) {
                images.push(descriptor);
            } else {
                return Err(oci_invalid(format!(
                    "unsupported manifest media type '{media_type}'"
                )));
            }
        }
        if nested.is_empty() {
            break;
        }
        depth = depth.saturating_add(1);
        if depth > OCI_INDEX_DEPTH {
            return Err(oci_invalid(format!(
                "image archive nests indexes deeper than {OCI_INDEX_DEPTH} levels"
            )));
        }
        oci_dedupe_by_digest(&mut nested);
        level = Vec::new();
        for body in oci_read_descriptors(source, links, &nested)? {
            let nested_index: serde_json::Value = serde_json::from_slice(&body)
                .map_err(|error| oci_invalid(format!("malformed image index: {error}")))?;
            level.extend(
                nested_index
                    .get("manifests")
                    .and_then(serde_json::Value::as_array)
                    .cloned()
                    .ok_or_else(|| oci_invalid("malformed image index: want a manifests array"))?,
            );
        }
    }
    oci_dedupe_by_digest(&mut images);
    if let Some((os, architecture)) = target {
        let matching: Vec<serde_json::Value> = images
            .iter()
            .filter(|descriptor| {
                descriptor
                    .pointer("/platform/os")
                    .and_then(serde_json::Value::as_str)
                    == Some(os)
                    && descriptor
                        .pointer("/platform/architecture")
                        .and_then(serde_json::Value::as_str)
                        == Some(architecture)
            })
            .cloned()
            .collect();
        if !matching.is_empty() {
            images = matching;
        }
    }
    if images.len() != 1 {
        return Err(oci_invalid(format!(
            "image archive holds {} images; want exactly one",
            images.len()
        )));
    }
    Ok(images)
}

fn oci_index_plan(
    source: OciSource<'_>,
    index: &[u8],
    links: &OciLinks,
    target: Option<(&str, &str)>,
) -> io::Result<OciPlan> {
    let images = oci_index_image(source, index, links, target)?;
    let body = oci_read_descriptors(source, links, &images)?.remove(0);
    let manifest: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|error| oci_invalid(format!("malformed image manifest: {error}")))?;
    let config_digest = manifest
        .pointer("/config/digest")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| oci_invalid("malformed image manifest: missing config"))?
        .to_owned();
    let descriptors = manifest
        .get("layers")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    if descriptors.is_empty() {
        return Err(oci_invalid("malformed image manifest: missing layers"));
    }
    let mut layer_digests = Vec::with_capacity(descriptors.len());
    for descriptor in &descriptors {
        let media_type = descriptor
            .get("mediaType")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if !OCI_LAYER_TYPES.contains(&media_type) {
            return Err(oci_invalid(format!(
                "unsupported layer media type '{media_type}'"
            )));
        }
        let digest = descriptor["digest"]
            .as_str()
            .ok_or_else(|| oci_invalid("malformed image manifest: layer has no digest"))?;
        layer_digests.push(digest.to_owned());
    }
    let member = |digest: &str| oci_resolve(links, &oci_blob_member(digest)?);
    Ok(OciPlan {
        config: member(&config_digest)?,
        config_label: config_digest.clone(),
        layers: layer_digests
            .iter()
            .map(|digest| member(digest))
            .collect::<io::Result<Vec<String>>>()?,
        layer_labels: layer_digests.clone(),
        config_digest: Some(config_digest),
        layer_digests: Some(layer_digests),
    })
}

fn oci_read_archive(
    image: &Path,
    blobs: Option<&Path>,
    target: Option<(&str, &str)>,
) -> io::Result<OciArchive> {
    let source = OciSource::new(image);
    let plan = oci_plan(source, target)?;
    oci_read_plan(source, &plan, blobs)
}

pub(crate) fn oci_visit_layer(
    layer: &Path,
    visit: impl FnMut(&dx_archive::Entry<'_>, &mut dyn Read) -> io::Result<()>,
) -> io::Result<()> {
    let mut file = io::BufReader::new(File::open(layer)?);
    let mut magic = [0u8; 4];
    let got = read_prefix(&mut file, &mut magic)?;
    let head = magic.get(..got).unwrap_or_default();
    let whole = io::BufReader::new(head.chain(file));
    let tar: Box<dyn Read + '_> = match oci_compression(head) {
        OciCompression::Gzip => Box::new(MultiGzDecoder::new(whole)),
        OciCompression::Zstd => Box::new(zstd_multi_frame_reader(whole)),
        OciCompression::None => Box::new(whole),
    };
    dx_archive::visit_decoded_layer(tar, OCI_ARCHIVE_LIMITS, visit)
}

fn oci_plan(source: OciSource<'_>, target: Option<(&str, &str)>) -> io::Result<OciPlan> {
    let scan = oci_scan(source)?;
    if let Some(manifest) = scan.manifest_json.as_ref() {
        oci_docker_plan(manifest, &scan.links)
    } else if let Some(index) = scan.index_json.as_ref() {
        oci_index_plan(source, index, &scan.links, target)
    } else if let OciSource::Dir(_) = source {
        Err(oci_invalid(
            "image directory has no index.json or manifest.json; want an OCI image layout directory",
        ))
    } else {
        Err(oci_invalid(
            "image archive has no manifest.json or index.json; want a docker save or OCI layout archive, not a rootfs layer",
        ))
    }
}

fn oci_read_plan(
    source: OciSource<'_>,
    plan: &OciPlan,
    blobs: Option<&Path>,
) -> io::Result<OciArchive> {
    let mut wanted: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, layer) in plan.layers.iter().enumerate() {
        wanted.entry(layer.as_str()).or_default().push(index);
    }
    let mut found_config: Option<Vec<u8>> = None;
    let mut layers: Vec<Option<OciLayer>> = vec![None; plan.layers.len()];
    let mut members: Vec<&str> = vec![plan.config.as_str()];
    members.extend(plan.layers.iter().map(String::as_str));
    oci_each_member(source, &members, |name, entry| {
        let is_config = name == plan.config && found_config.is_none();
        let pending: Vec<usize> = wanted
            .get(name)
            .map(|indexes| {
                indexes
                    .iter()
                    .copied()
                    .filter(|&index| layers.get(index).is_some_and(Option::is_none))
                    .collect()
            })
            .unwrap_or_default();
        if !is_config && pending.is_empty() {
            return Ok(());
        }
        let read = if is_config {
            let mut body = Vec::new();
            let _unused1007 = entry.read_to_end(&mut body).map_err(oci_malformed)?;
            let read = if pending.is_empty() {
                None
            } else {
                Some(oci_copy_layer(io::Cursor::new(body.clone()), name, blobs)?)
            };
            found_config = Some(body);
            read
        } else {
            Some(oci_copy_layer(entry, name, blobs)?)
        };
        if let Some(layer) = read {
            for index in pending {
                if let Some(slot) = layers.get_mut(index) {
                    *slot = Some(layer.clone());
                }
            }
        }
        Ok(())
    })?;
    let config = found_config.ok_or_else(|| {
        oci_invalid(format!(
            "image archive is missing its config blob '{}'",
            plan.config_label
        ))
    })?;
    let config_digest = format!("sha256:{}", dx_digest::sha256_hex(&config));
    if plan
        .config_digest
        .as_ref()
        .is_some_and(|expected| *expected != config_digest)
    {
        return Err(oci_invalid(format!(
            "image archive blob '{}' does not match its digest",
            plan.config_label
        )));
    }
    let mut found = Vec::with_capacity(layers.len());
    for (index, (slot, label)) in layers.into_iter().zip(&plan.layer_labels).enumerate() {
        let layer = slot
            .ok_or_else(|| oci_invalid(format!("image archive is missing its layer '{label}'")))?;
        if plan
            .layer_digests
            .as_ref()
            .is_some_and(|expected| expected.get(index) != Some(&layer.digest))
        {
            return Err(oci_invalid(format!(
                "image archive blob '{label}' does not match its digest"
            )));
        }
        found.push(layer);
    }
    let parsed_config: serde_json::Value = serde_json::from_slice(&config)
        .map_err(|error| oci_invalid(format!("malformed image config: {error}")))?;
    let diff_ids: Vec<&str> = parsed_config
        .pointer("/rootfs/diff_ids")
        .and_then(serde_json::Value::as_array)
        .map(|ids| ids.iter().filter_map(|id| id.as_str()).collect())
        .unwrap_or_default();
    let computed: Vec<&str> = found.iter().map(|layer| layer.diff_id.as_str()).collect();
    if diff_ids != computed {
        return Err(oci_invalid(
            "image archive config rootfs.diff_ids do not match its layers",
        ));
    }
    Ok(OciArchive {
        config_digest,
        config,
        layers: found,
    })
}

fn oci_copy_layer(reader: impl Read, name: &str, blobs: Option<&Path>) -> io::Result<OciLayer> {
    let Some(dir) = blobs else {
        return oci_read_layer(reader, name, None);
    };
    let mut staged = dx_atomic_fs::StagedFile::create(&dir.join(".layer"))?;
    let layer = oci_read_layer(reader, name, Some(staged.file_mut()))?;
    staged.commit_as(&dir.join(layer.digest.trim_start_matches("sha256:")))?;
    Ok(layer)
}

#[cfg(test)]
fn oci_declared_image_id(image: &Path, platform: &str) -> io::Result<String> {
    let (os, architecture) = oci_check_source(image, platform)?;
    let archive = oci_read_archive(image, None, Some((os, architecture)))?;
    oci_check_config(&archive, os, architecture)?;
    Ok(archive.config_digest)
}

fn oci_layout_config_digest(layout: &Path) -> Result<String, OciError> {
    let index = oci_layout_json(&layout.join("index.json"))?;
    let digest = index
        .pointer("/manifests/0/digest")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let manifest = oci_layout_json(
        &layout
            .join("blobs")
            .join("sha256")
            .join(digest.trim_start_matches("sha256:")),
    )?;
    manifest
        .pointer("/config/digest")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or(OciError::NoConfigDigest)
}

fn oci_sign_pushed(sign: &OciSign<'_>, push: &OciPush<'_>, digest: &str) -> Result<(), OciError> {
    let reference = format!("{}/{}@{digest}", push.registry, push.repository);
    let mut builder = tempfile::Builder::new();
    let _unused1119 = builder.prefix("dx-cosign-docker-config-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _unused1123 = builder.permissions(PermissionsExt::from_mode(0o700));
    }
    let docker_config = builder.tempdir().map_err(OciError::DockerConfigDir)?;
    let result = write_docker_config(
        docker_config.path(),
        push.registry,
        push.creds.user,
        push.creds.secret,
    )
    .and_then(|()| {
        let sbom = sign.sbom.map(|path| path.to_string_lossy().into_owned());
        sign_image(
            &sign.pin,
            sign.identity,
            &reference,
            sbom.as_deref(),
            docker_config.path(),
        )
    });
    let shown = docker_config.path().display().to_string();
    if let Err(error) = docker_config.close() {
        drop(writeln!(
            io::stderr(),
            "oci_deploy: warning: cannot remove the cosign login at {shown}: {error}"
        ));
    }
    result.map_err(OciError::Sign)?;
    drop(writeln!(
        io::stdout(),
        "oci_deploy: signed {reference} ({})",
        sign.identity.describe()
    ));
    if sign.sbom.is_some() {
        drop(writeln!(
            io::stdout(),
            "oci_deploy: attested {reference} with the spdxjson SBOM"
        ));
    }
    Ok(())
}

fn oci_layout_manifest_digest(layout: &Path) -> Result<String, OciError> {
    oci_layout_json(&layout.join("index.json"))?
        .pointer("/manifests/0/digest")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or(OciError::NoManifestDigest)
}

fn oci_sign_plan_lines(
    mode: &str,
    identity: Option<&SignIdentity>,
    reference: &str,
    sbom: Option<&str>,
    cosign_repository: &str,
) -> Vec<String> {
    if mode == "off" {
        return vec!["  sign: off".to_owned()];
    }
    let shown = SignIdentity::Oidc {
        repository: String::new(),
    };
    let mut lines = vec![identity.map_or_else(
        || format!("  sign: none ({mode}); a live run with an identity runs:"),
        |signer| format!("  sign: {}", signer.describe()),
    )];
    for step in image_steps("cosign", identity.unwrap_or(&shown), reference, sbom) {
        if matches!(step.get(1).map(String::as_str), Some("sign" | "attest")) {
            lines.push(format!("  {}", step.join(" ")));
        }
    }
    if !cosign_repository.is_empty() {
        lines.push(format!(
            "  signatures: {cosign_repository} (COSIGN_REPOSITORY)"
        ));
    }
    lines
}

fn oci_live_push(image: &Path, outdir: &Path, push: &OciPush<'_>) -> i32 {
    let target = match registry::RegistryRef::parse(push.registry, push.repository) {
        Ok(target) => target,
        Err(error) => {
            drop(writeln!(io::stderr(), "oci_deploy: {error}"));
            return 1;
        }
    };
    let client = match http::client() {
        Ok(client) => client,
        Err(error) => {
            drop(writeln!(io::stderr(), "oci_deploy: {error}"));
            return 1;
        }
    };
    oci_live_push_to(&client, &target, image, outdir, push)
}

fn oci_live_push_to(
    client: &dx_http::Client,
    target: &registry::RegistryRef,
    image: &Path,
    outdir: &Path,
    push: &OciPush<'_>,
) -> i32 {
    let OciPush {
        registry,
        repository,
        tag,
        platform,
        creds,
        sign,
    } = *push;
    let pushed = oci_build_layout(image, outdir, registry, repository, tag, platform)
        .map_err(OciError::Layout)
        .and_then(|layout| {
            let config = oci_layout_config_digest(&layout)?;
            let digest = registry::push_layout(client, target, tag, &layout, creds)
                .map_err(OciError::Push)?;
            Ok((digest, config))
        });
    match pushed {
        Ok((digest, config)) => {
            drop(writeln!(
                io::stdout(),
                "oci_deploy: pushed {registry}/{repository}:{tag}@{digest} (config {config})"
            ));
            let Some(signer) = sign else {
                drop(writeln!(io::stdout(), "oci_deploy: not signed"));
                return 0;
            };
            match oci_sign_pushed(&signer, push, &digest) {
                Ok(()) => 0,
                Err(error) => {
                    drop(writeln!(io::stderr(), "oci_deploy: {error}"));
                    1
                }
            }
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "oci_deploy: {error}"));
            1
        }
    }
}

fn oci_main_live(
    env: &Env,
    run: &DeployRun,
    image: &Path,
    (registry, repository, tag, platform): (&str, &str, &str, &str),
    checks: &OciChecks,
    (identity, sbom): (Option<&SignIdentity>, Option<&Path>),
) -> i32 {
    let outdir = run.outdir();
    let signing = &checks.signing;
    let Some(secrets) = OCI_GATE.live_secrets(|key: &str| env.or_empty(key), Some(tag)) else {
        return 1;
    };
    if checks.scan != ScanMode::Off {
        let staged = match oci_build_layout(image, outdir, registry, repository, tag, platform) {
            Ok(layout) => layout,
            Err(error) => {
                drop(writeln!(io::stderr(), "oci_deploy: {error}"));
                return 1;
            }
        };
        if scan_and_report(env, &staged, checks, |args| run_trivy(env, args)) != 0i32 {
            drop(writeln!(
                io::stderr(),
                "oci_deploy: refusing to push an image with scan findings"
            ));
            return 1;
        }
    }
    let cosign = if identity.is_some() {
        match run.resolve(&signing.cosign_rloc) {
            Some(path) => Some(path.to_string_lossy().into_owned()),
            None => return 1,
        }
    } else {
        None
    };
    let sign = identity
        .zip(cosign.as_deref())
        .map(|(signer, path)| OciSign {
            identity: signer,
            pin: CosignPin {
                path,
                sha256: &signing.cosign_sha256,
                version: &signing.cosign_version,
            },
            sbom,
        });
    oci_live_push(
        image,
        outdir,
        &OciPush {
            creds: registry::Credentials {
                user: secrets.get("OCI_API_USER"),
                secret: secrets.get("OCI_API_TOKEN"),
            },
            platform,
            registry,
            repository,
            sign,
            tag,
        },
    )
}

pub(crate) fn oci_main(
    env: &Env,
    image_rloc: &str,
    target: &OciTarget<'_>,
    checks: &OciChecks,
    argv: &[String],
) -> i32 {
    let OciTarget {
        registry,
        repository,
        tag,
        platform,
    } = *target;
    let Some(run) = DeployRun::start(
        env,
        "oci_deploy",
        "the layout is exactly the file pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let outdir = run.outdir();
    let Some(image) = run.resolve_anchored(image_rloc, "index.json") else {
        return 1;
    };
    let signing = &checks.signing;
    let Some(sign_mode) = SignMode::parse(&signing.mode) else {
        drop(writeln!(
            io::stderr(),
            "oci_deploy: invalid sign '{}'",
            signing.mode
        ));
        return 1;
    };
    let live = OwnerGate::requested(|key: &str| env.or_empty(key));
    let identity = match plan_identity(sign_mode, &|key: &str| env.or_empty(key)) {
        Ok(identity) => identity,
        Err(error) if live => {
            drop(writeln!(io::stderr(), "oci_deploy: {error}"));
            return 1;
        }
        Err(error) => {
            drop(writeln!(
                io::stdout(),
                "oci_deploy: {error}; a live run would fail"
            ));
            None
        }
    };
    let Some(sbom) = run.resolve_optional(&signing.sbom_rloc) else {
        return 1;
    };
    let bytes = match tree_bytes(&image) {
        Ok(bytes) => bytes,
        Err(error) => {
            drop(writeln!(
                io::stderr(),
                "oci_deploy: cannot measure {}: {error}",
                image.display()
            ));
            return 1;
        }
    };
    if live {
        return oci_main_live(
            env,
            &run,
            &image,
            (registry, repository, tag, platform),
            checks,
            (identity.as_ref(), sbom.as_deref()),
        );
    }
    match oci_build_layout(&image, outdir, registry, repository, tag, platform) {
        Ok(layout) => {
            let build_mode = deploy_build_mode(env);
            drop(writeln!(
                io::stdout(),
                "oci_deploy: staged {registry}/{repository}:{tag} (build_mode: {build_mode})"
            ));
            drop(writeln!(io::stdout(), "  layout: {}", layout.display()));
            drop(writeln!(
                io::stdout(),
                "  index: {}",
                layout.join("index.json").display()
            ));
            drop(writeln!(io::stdout(), "  size: {bytes} bytes"));
            match oci_layout_manifest_digest(&layout) {
                Ok(digest) => {
                    let sbom_name = sbom
                        .as_deref()
                        .and_then(Path::file_name)
                        .map(|name| name.to_string_lossy().into_owned());
                    for line in oci_sign_plan_lines(
                        &signing.mode,
                        identity.as_ref(),
                        &format!("{registry}/{repository}@{digest}"),
                        sbom_name.as_deref(),
                        &env.or_empty("COSIGN_REPOSITORY"),
                    ) {
                        drop(writeln!(io::stdout(), "{line}"));
                    }
                }
                Err(error) => {
                    drop(writeln!(io::stderr(), "oci_deploy: {error}"));
                    return 1;
                }
            }
            scan_and_report(env, &layout, checks, |args| run_trivy(env, args))
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "oci_deploy: {error}"));
            1
        }
    }
}

#[cfg(test)]
#[path = "oci_tests/mod.rs"]
mod tests;
