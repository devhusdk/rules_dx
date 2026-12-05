use std::fmt::Write as _;
use std::fs;
use std::io::Error;
use std::path::Path;

use crate::util::{Failure, Outcome, has_extension, reject, usage};
use crate::xcode::{Tools, components};

#[derive(Debug, Default, PartialEq, Eq)]
/// The declared.
pub struct Declared {
    /// The platforms.
    pub platforms: Vec<String>,
    /// The versions.
    pub versions: Vec<String>,
}

#[must_use]
/// Implements declared.
#[inline]
pub fn declared(loads: &str, version_min: &str) -> Declared {
    let mut found = Declared::default();
    let mut command = "";
    for line in loads.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [first, second, ..] = fields[..] else {
            continue;
        };
        if first == "cmd" {
            command = second;
        }
        match (command, first) {
            ("LC_BUILD_VERSION", "platform") => found.platforms.push(second.to_owned()),
            ("LC_BUILD_VERSION", "minos") => found.versions.push(second.to_owned()),
            ("LC_VERSION_MIN_IPHONEOS", "version") => {
                found.platforms.push(version_min.to_owned());
                found.versions.push(second.to_owned());
            }
            ("LC_VERSION_MIN_MACOSX", "version") => {
                found.platforms.push("1".to_owned());
                found.versions.push(second.to_owned());
            }
            _ => {}
        }
    }
    found
}

fn platform_name(number: &str) -> String {
    match number {
        "1" => "macosx".to_owned(),
        "2" => "iphoneos".to_owned(),
        "7" => "iphonesimulator".to_owned(),
        other => format!("platform {other}"),
    }
}

fn newest(versions: &[String]) -> &str {
    versions.iter().fold("", |best, version| {
        if best.is_empty() || components(version) > components(best) {
            version
        } else {
            best
        }
    })
}

/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn run(tools: &Tools<'_>, args: &[String]) -> Outcome {
    let [
        kind,
        report,
        cell,
        sdk,
        platform,
        arch,
        deployment,
        xcode,
        sdk_version,
        inputs @ ..,
    ] = args
    else {
        return Err(usage(
            "usage: apple_ops library-check <kind> <report> <cell> <sdk> <platform> <arch> <deployment> <xcode> <sdk-version> <input>...",
        ));
    };
    let owner = kind.rsplit('_').next().unwrap_or(kind);
    let os = if sdk == "macosx" { "macOS" } else { "iOS" };
    let version_min = if arch == "x86_64" { "7" } else { "2" };

    let mut text = format!(
        "cell={cell}\nsdk={sdk}\nsdk_version={sdk_version}\ndeployment={deployment}\nxcode={xcode}\n"
    );
    for input in inputs {
        let name = Path::new(input)
            .file_name()
            .map_or_else(|| input.clone(), |file| file.to_string_lossy().into_owned());
        let (what, key) = if has_extension(&name, "a") {
            (format!("library archive {name}"), "archive")
        } else {
            (format!("framework binary {name}"), "framework")
        };
        let lipo = tools.xcrun(&["lipo", "-archs", input]);
        if !lipo.success() {
            return Err(reject(format!("{what} is not a Mach-O file")));
        }
        let archs = lipo.stdout.trim_end_matches('\n');
        if !archs.split(' ').any(|have| have == arch) {
            return Err(reject(format!(
                "{what} carries {archs}, want {arch} for {cell}"
            )));
        }
        let otool = tools.xcrun(&["otool", "-arch", arch, "-l", input]);
        let loads = if otool.success() {
            otool.stdout
        } else {
            String::new()
        };
        let Declared {
            platforms,
            versions,
        } = declared(&loads, version_min);
        if platforms.is_empty() {
            return Err(reject(format!(
                "{what} declares no build platform; rebuild it for {sdk}"
            )));
        }
        let mut unique = platforms;
        unique.sort();
        unique.dedup();
        for found in &unique {
            if found != platform {
                return Err(reject(format!(
                    "{what} is built for {}, want {sdk} for {cell}",
                    platform_name(found)
                )));
            }
        }
        let newest = newest(&versions);
        if !newest.is_empty() && components(newest) > components(deployment) {
            return Err(reject(format!(
                "{what} needs {os} {newest}, above the {owner} deployment {deployment}"
            )));
        }
        writeln!(
            text,
            "{key}={name} arch={arch} platform={sdk} minos={newest}"
        )
        .unwrap_or_default();
    }
    fs::write(Path::new(report), text)
        .map_err(|error: Error| -> Failure { usage(format!("cannot write {report}: {error}")) })?;
    Ok(0)
}
