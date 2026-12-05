use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::util::{Failure, Outcome, reject, unzip, usage};
use crate::xcode::{PLUTIL, Tools, components};

/// The prefix.
pub const PREFIX: &str = "apple_ios_xcframework";

#[derive(Debug, Default, PartialEq, Eq)]
/// The slice.
pub struct Slice {
    /// The install name.
    pub install_name: String,
    /// The minos.
    pub minos: String,
    /// The platforms.
    pub platforms: Vec<String>,
}

#[must_use]
/// Implements parse slice.
#[inline]
pub fn parse_slice(loads: &str) -> Slice {
    let mut found = Slice::default();
    let mut command = "";
    for line in loads.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [first, second, ..] = fields[..] else {
            continue;
        };
        if first == "cmd" {
            command = second;
        }
        match first {
            "platform" => found.platforms.push(second.to_owned()),
            "minos" => {
                if found.minos.is_empty() || components(second) > components(&found.minos) {
                    second.clone_into(&mut found.minos);
                }
            }
            "name" if command == "LC_ID_DYLIB" && found.install_name.is_empty() => {
                second.clone_into(&mut found.install_name);
            }
            _ => {}
        }
    }
    found.platforms.sort();
    found.platforms.dedup();
    found
}

/// One library of the xcframework, as its index entry and unpacked files describe it.
struct Library<'a> {
    archs: String,
    binary: PathBuf,
    code: &'static str,
    entry: String,
    environment: &'static str,
    identifier: &'a str,
    index_plist: PathBuf,
    sdk: &'static str,
    what: String,
}

struct Check<'a> {
    bundle_id: &'a str,
    deployment: &'a str,
    headers: &'a [String],
    name: &'a str,
    resources: &'a [&'a str],
    tools: &'a Tools<'a>,
    version: &'a str,
}

impl Check<'_> {
    fn expect(&self, key: &str, plist: &Path, want: &str, what: &str) -> Result<(), Failure> {
        let got = self.value(key, plist).unwrap_or_default();
        if got == want {
            Ok(())
        } else {
            Err(reject(format!("{what} has {key} '{got}', want '{want}'")))
        }
    }

    fn layout(&self, framework: &Path, path: &str, identifier: &str) -> Result<(), Failure> {
        let name = self.name;
        let modulemap = framework.join("Modules/module.modulemap");
        if !modulemap.is_file() {
            return Err(reject(format!(
                "library {identifier} has no {path}/Modules/module.modulemap"
            )));
        }
        let module_text =
            String::from_utf8_lossy(&fs::read(&modulemap).unwrap_or_default()).into_owned();
        if !module_text.contains(&format!("framework module {name} ")) {
            return Err(reject(format!(
                "{identifier}/{path}/Modules/module.modulemap declares no framework module {name}"
            )));
        }
        for header in self.headers {
            if !framework.join("Headers").join(header).is_file() {
                return Err(reject(format!(
                    "library {identifier} misses public header Headers/{header}"
                )));
            }
        }
        for resource in self
            .resources
            .iter()
            .filter(|resource| !resource.is_empty())
        {
            if !framework.join(resource).is_file() {
                return Err(reject(format!(
                    "library {identifier} misses resource {path}/{resource}"
                )));
            }
        }
        Ok(())
    }

    fn library(
        &self,
        root: &Path,
        index: usize,
        identifier: &str,
        found: &mut Vec<String>,
        text: &mut String,
    ) -> Result<(), Failure> {
        let name = self.name;
        let index_plist = root.join("Info.plist");
        let entry = format!("AvailableLibraries.{index}");
        let platform = self
            .value(&format!("{entry}.SupportedPlatform"), &index_plist)
            .unwrap_or_default();
        if platform != "ios" {
            return Err(reject(format!(
                "library {identifier} is for '{platform}', want ios"
            )));
        }
        let variant = self
            .value(&format!("{entry}.SupportedPlatformVariant"), &index_plist)
            .unwrap_or_default();
        let (environment, sdk, code, supported) = match variant.as_str() {
            "" => ("device", "iphoneos", "2", "iPhoneOS"),
            "simulator" => ("simulator", "iphonesimulator", "7", "iPhoneSimulator"),
            _ => {
                return Err(reject(format!(
                    "library {identifier} has variant '{variant}', want device or simulator"
                )));
            }
        };
        let path = self
            .value(&format!("{entry}.LibraryPath"), &index_plist)
            .unwrap_or_default();
        if path != format!("{name}.framework") {
            return Err(reject(format!(
                "library {identifier} has path '{path}', want {name}.framework"
            )));
        }
        let framework = root.join(identifier).join(&path);
        let binary = framework.join(name);
        if !binary.is_file() {
            return Err(reject(format!(
                "library {identifier} has no binary {path}/{name}"
            )));
        }
        let lipo = self
            .tools
            .xcrun(&["lipo", "-archs", &binary.to_string_lossy()]);
        if !lipo.success() {
            return Err(reject(format!(
                "binary {identifier}/{path}/{name} is not a Mach-O file"
            )));
        }
        let archs = lipo.stdout.trim_end_matches('\n').to_owned();
        let plist = framework.join("Info.plist");
        if !plist.is_file() {
            return Err(reject(format!(
                "library {identifier} has no {path}/Info.plist"
            )));
        }
        let what = format!("{identifier}/{path}");
        self.expect("CFBundleIdentifier", &plist, self.bundle_id, &what)?;
        self.expect("CFBundleExecutable", &plist, name, &what)?;
        self.expect("CFBundlePackageType", &plist, "FMWK", &what)?;
        self.expect("CFBundleShortVersionString", &plist, self.version, &what)?;
        self.expect("MinimumOSVersion", &plist, self.deployment, &what)?;
        self.expect("CFBundleSupportedPlatforms.0", &plist, supported, &what)?;
        self.layout(&framework, &path, identifier)?;
        let lib = Library {
            archs,
            binary,
            code,
            entry,
            environment,
            identifier,
            index_plist,
            sdk,
            what,
        };
        self.slices(&lib, found, text)
    }

    fn slice(
        &self,
        cell: &str,
        arch: &str,
        binary: &Path,
        sdk: &str,
        code: &str,
    ) -> Result<Slice, Failure> {
        let otool = self
            .tools
            .xcrun(&["otool", "-arch", arch, "-l", &binary.to_string_lossy()]);
        let loads = if otool.success() {
            otool.stdout
        } else {
            String::new()
        };
        let slice = parse_slice(&loads);
        if slice.platforms != [code] {
            return Err(reject(format!(
                "slice {cell} declares build platform '{}', want {code} for {sdk}",
                slice.platforms.join(" ")
            )));
        }
        if slice.minos.is_empty() {
            return Err(reject(format!(
                "slice {cell} declares no minimum iOS version"
            )));
        }
        if components(&slice.minos) > components(self.deployment) {
            return Err(reject(format!(
                "slice {cell} needs iOS {}, above the framework deployment {}",
                slice.minos, self.deployment
            )));
        }
        let want = format!("@rpath/{0}.framework/{0}", self.name);
        if slice.install_name != want {
            return Err(reject(format!(
                "slice {cell} installs as '{}', want {want}",
                slice.install_name
            )));
        }
        Ok(slice)
    }

    fn slices(
        &self,
        lib: &Library<'_>,
        found: &mut Vec<String>,
        text: &mut String,
    ) -> Result<(), Failure> {
        let mut listed: Vec<String> = Vec::new();
        let mut position = 0_usize;
        while let Some(arch) = self.value(
            &format!("{}.SupportedArchitectures.{position}", lib.entry),
            &lib.index_plist,
        ) {
            let cell = format!("{}/{arch}", lib.environment);
            if found.contains(&cell) {
                return Err(reject(format!(
                    "slice {cell} appears in more than one library"
                )));
            }
            found.push(cell.clone());
            listed.push(arch.clone());
            if !lib.archs.split_whitespace().any(|have| have == arch) {
                return Err(reject(format!(
                    "binary {}/{} carries {}, want {arch} for {cell}",
                    lib.what, self.name, lib.archs
                )));
            }
            let slice = self.slice(&cell, &arch, &lib.binary, lib.sdk, lib.code)?;
            text.push_str(&format!(
                "slice={cell} library={} platform={} minos={} install_name={}\n",
                lib.identifier, lib.sdk, slice.minos, slice.install_name
            ));
            position += 1;
        }
        if listed.is_empty() {
            return Err(reject(format!(
                "library {} lists no architectures",
                lib.identifier
            )));
        }
        for arch in lib.archs.split_whitespace() {
            if !listed.iter().any(|have| have == arch) {
                return Err(reject(format!(
                    "binary {}/{} carries {arch}, which library {} does not list",
                    lib.what, self.name, lib.identifier
                )));
            }
        }
        Ok(())
    }

    fn value(&self, key: &str, plist: &Path) -> Option<String> {
        let out = self.tools.tool(
            PLUTIL,
            &["-extract", key, "raw", "-o", "-", &plist.to_string_lossy()],
        );
        out.success()
            .then(|| out.stdout.trim_end_matches('\n').to_owned())
    }
}

fn write(path: &Path, result: io::Result<()>) -> Result<(), Failure> {
    result.map_err(|error| usage(format!("cannot write {}: {error}", path.display())))
}

fn verify(tools: &Tools<'_>, args: &[String], work: &Path) -> Result<(), Failure> {
    let &[
        ref report,
        ref out,
        ref archive,
        ref name,
        ref bundle_id,
        ref version,
        ref deployment,
        ref xcode,
        ref slices,
        ref resources,
        ref headers @ ..,
    ] = args
    else {
        return Err(usage(
            "usage: apple_ops xcframework-check <report> <out> <archive> <name> <bundle-id> <version> <deployment> <xcode> <slices> <resources> <header>...",
        ));
    };
    let archive_path = Path::new(archive);
    let archive_name = archive_path.file_name().map_or_else(
        || archive.clone(),
        |base| base.to_string_lossy().into_owned(),
    );
    if let Err(error) = fs::create_dir_all(work)
        .map_err(|error| error.to_string())
        .and_then(|()| unzip(archive_path, work).map_err(|error| error.to_string()))
    {
        return Err(reject(format!("{archive_name} does not unpack: {error}")));
    }
    let root = work.join(format!("{name}.xcframework"));
    let index_plist = root.join("Info.plist");
    if !index_plist.is_file() {
        return Err(reject(format!("{name}.xcframework has no Info.plist")));
    }
    let resource_names: Vec<&str> = resources.split('\n').collect();
    let check = Check {
        bundle_id,
        deployment,
        headers,
        name,
        resources: &resource_names,
        tools,
        version,
    };
    let mut text = format!(
        "xcframework={name}\nbundle_id={bundle_id}\nversion={version}\ndeployment={deployment}\nxcode={xcode}\nresources={}\n",
        resource_names.join(",")
    );
    let mut found: Vec<String> = Vec::new();
    let mut index = 0_usize;
    while let Some(identifier) = check.value(
        &format!("AvailableLibraries.{index}.LibraryIdentifier"),
        &index_plist,
    ) {
        check.library(&root, index, &identifier, &mut found, &mut text)?;
        index += 1;
    }
    if index == 0 {
        return Err(reject(format!("{name}.xcframework lists no libraries")));
    }
    let declared: Vec<&str> = slices.split(',').filter(|cell| !cell.is_empty()).collect();
    for want in &declared {
        if !found.iter().any(|cell| cell == want) {
            return Err(reject(format!(
                "{name}.xcframework misses the declared slice {want}"
            )));
        }
    }
    for cell in &found {
        if !declared.contains(&cell.as_str()) {
            return Err(reject(format!(
                "{name}.xcframework carries the undeclared slice {cell}"
            )));
        }
    }

    dx_atomic_fs::discard_dir(work);
    write(Path::new(out), fs::copy(archive_path, out).map(|_| ()))?;
    write(
        Path::new(report),
        dx_atomic_fs::write_scratch(Path::new(report), text.as_bytes()),
    )
}

/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn run(tools: &Tools<'_>, args: &[String]) -> Outcome {
    let report = args.first().map_or("", String::as_str);
    let work = PathBuf::from(format!("{report}.unpacked"));
    dx_atomic_fs::discard_dir(&work);
    let result = verify(tools, args, &work);
    dx_atomic_fs::discard_dir(&work);
    if result.is_err()
        && let Some(out) = args.get(1)
    {
        dx_atomic_fs::discard_file(out);
    }
    result.map(|()| 0)
}
