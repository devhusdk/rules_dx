#[cfg(target_os = "linux")]
use super::Mounted;
#[cfg(target_os = "linux")]
use super::paths::resolved;
#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "linux")]
use std::io;
#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
pub(super) struct OwnMounts<'own> {
    pub(super) mounts: &'own [Mount],
    pub(super) namespace: Option<&'own Path>,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Mount {
    device: String,
    layers: Vec<PathBuf>,
    point: PathBuf,
    root: PathBuf,
    writable: bool,
}

#[cfg(target_os = "linux")]
impl Mount {
    fn same_place(&self, other: &Self) -> bool {
        self.device == other.device && self.point == other.point && self.root == other.root
    }
}

#[cfg(target_os = "linux")]
pub(super) fn parse_mounts(mountinfo: &str) -> Vec<Mount> {
    mountinfo
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ');
            let device = fields.nth(2)?.to_owned();
            let root = PathBuf::from(unescape_mount(fields.next()?));
            let point = PathBuf::from(unescape_mount(fields.next()?));
            let options = fields.next()?;
            let (_, filesystem) = line.split_once(" - ")?;
            let mut described = filesystem.split(' ');
            let kind = described.next().unwrap_or_default();
            let super_options = described.nth(1).unwrap_or_default();
            let writable = [options, super_options]
                .iter()
                .all(|list| !list.split(',').any(|option| option == "ro"));
            let layers = if kind == "overlay" {
                overlay_layers(super_options)
            } else {
                Vec::new()
            };
            Some(Mount {
                device,
                layers,
                point,
                root,
                writable,
            })
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn overlay_layers(super_options: &str) -> Vec<PathBuf> {
    super_options
        .split(',')
        .filter_map(|option| option.split_once('='))
        .filter(|&(key, _)| {
            matches!(
                key,
                "lowerdir" | "lowerdir+" | "upperdir" | "workdir" | "datadir+"
            )
        })
        .flat_map(|(_, dirs)| dirs.split(':'))
        .filter(|dir| dir.starts_with('/'))
        .map(|dir| PathBuf::from(unescape_mount(dir)))
        .collect()
}

#[cfg(target_os = "linux")]
fn unescape_mount(field: &str) -> String {
    let mut out = Vec::with_capacity(field.len());
    let mut rest = field.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        let decoded = tail.get(..3).filter(|_| byte == b'\\').and_then(octal_byte);
        if let Some(value) = decoded {
            out.push(value);
            rest = tail.get(3..).unwrap_or_default();
        } else {
            out.push(byte);
            rest = tail;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(target_os = "linux")]
fn octal_byte(digits: &[u8]) -> Option<u8> {
    digits.iter().try_fold(0u8, |value, digit| {
        let step = digit.checked_sub(b'0').filter(|step| *step < 8)?;
        value.checked_mul(8)?.checked_add(step)
    })
}

#[cfg(target_os = "linux")]
pub(super) fn host_paths(theirs: &[Mount], own: &[Mount]) -> Vec<Mounted> {
    let mirrored = |mount: &Mount| own.iter().any(|host| host.same_place(mount));
    let cloned = theirs
        .iter()
        .any(|mount| mount.point == Path::new("/") && mirrored(mount));
    theirs
        .iter()
        .filter(|mount| !(cloned && mirrored(mount)))
        .flat_map(|mount| {
            on_host(&mount.device, &mount.root, own)
                .map(|path| Mounted::new(path, mount.writable))
                .into_iter()
                .chain(
                    mount
                        .layers
                        .iter()
                        .map(|layer| Mounted::new(layer.clone(), false)),
                )
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn on_host(device: &str, inner: &Path, own: &[Mount]) -> Option<PathBuf> {
    own.iter()
        .filter(|host| host.device == device)
        .filter_map(|host| Some((host, inner.strip_prefix(&host.root).ok()?)))
        .max_by_key(|&(host, _)| host.root.components().count())
        .map(|(host, rest)| host.point.join(rest))
}

#[cfg(target_os = "linux")]
pub(super) fn seen_from_host(path: &Path, theirs: &[Mount], own: &[Mount]) -> Option<PathBuf> {
    let mount = theirs
        .iter()
        .filter(|mount| path.starts_with(&mount.point))
        .max_by_key(|mount| mount.point.components().count())?;
    let rest = path.strip_prefix(&mount.point).ok()?;
    on_host(&mount.device, &mount.root.join(rest), own)
}

#[cfg(target_os = "linux")]
pub(super) fn their_mounts(proc_dir: &Path, own: &OwnMounts<'_>) -> io::Result<Option<Vec<Mount>>> {
    let namespace = fs::read_link(proc_dir.join("ns").join("mnt")).ok();
    if namespace.is_some() && namespace.as_deref() == own.namespace {
        return Ok(None);
    }
    let mountinfo = fs::read_to_string(proc_dir.join("mountinfo"))?;
    Ok(Some(parse_mounts(&mountinfo)))
}

#[cfg(target_os = "linux")]
pub(super) fn other_mounts(theirs: &[Mount], own: &OwnMounts<'_>) -> Vec<Mounted> {
    host_paths(theirs, own.mounts)
        .into_iter()
        .map(|mounted| Mounted::new(resolved(&mounted.path), mounted.writable))
        .collect()
}
