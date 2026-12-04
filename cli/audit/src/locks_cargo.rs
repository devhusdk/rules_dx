use crate::locks;
use crate::vuln::LockedPackage;
use dx_error::DxError;

#[derive(Clone, Debug, Eq, PartialEq)]
/// The cargo lock entry type.
pub struct CargoLockEntry {
    /// The checksum.
    pub checksum: Option<String>,
    /// The dependencies.
    pub dependencies: Vec<(String, String)>,
    /// The name.
    pub name: String,
    /// The source.
    pub source: Option<String>,
    /// The version.
    pub version: String,
}

/// Parse cargo lock.
#[inline]
pub fn parse_cargo_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let lockfile: cargo_lock::Lockfile = text
        .parse()
        .map_err(|error: cargo_lock::Error| DxError::failure(format!("invalid lock: {error}")))?;
    if lockfile.packages.is_empty() {
        return Err(DxError::failure("invalid lock: missing [[package]]"));
    }
    let mut out = Vec::new();
    for package in &lockfile.packages {
        let name = package.name.as_str().to_owned();
        let version = package.version.to_string();
        if name.trim().is_empty() || version.trim().is_empty() {
            return Err(DxError::failure(
                "invalid lock: empty package name or version",
            ));
        }
        let Some(ref source) = package.source else {
            continue;
        };
        if source.is_git() {
            out.push(LockedPackage {
                is_git: true,
                ..LockedPackage::new("cargo", name, version)
            });
            continue;
        }
        if source.is_path() {
            continue;
        }
        out.push(LockedPackage::new("cargo", name, version));
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    out.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
    Ok(out)
}

/// Cargo lock graph.
#[inline]
pub fn cargo_lock_graph(input: &str) -> Result<Vec<CargoLockEntry>, DxError> {
    let text = locks::strip_bom(input);
    let lockfile: cargo_lock::Lockfile = text
        .parse()
        .map_err(|error: cargo_lock::Error| DxError::failure(format!("invalid lock: {error}")))?;
    if lockfile.packages.is_empty() {
        return Err(DxError::failure("invalid lock: missing [[package]]"));
    }
    let mut out: Vec<CargoLockEntry> = lockfile
        .packages
        .iter()
        .map(|package| {
            let mut dependencies: Vec<(String, String)> = package
                .dependencies
                .iter()
                .map(|dependency| {
                    (
                        dependency.name.as_str().to_owned(),
                        dependency.version.to_string(),
                    )
                })
                .collect();
            dependencies.sort();
            CargoLockEntry {
                name: package.name.as_str().to_owned(),
                version: package.version.to_string(),
                source: package.source.as_ref().map(ToString::to_string),
                checksum: package.checksum.as_ref().map(ToString::to_string),
                dependencies,
            }
        })
        .collect();
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    Ok(out)
}
