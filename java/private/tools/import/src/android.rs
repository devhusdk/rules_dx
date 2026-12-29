use crate::projects::{Android, Project};
use alloc::collections::{BTreeMap, BTreeSet};
use dx_import::Unmoved;
use dx_lock::Error;
use std::fs;
use std::io;
use std::path::Path;

const LOWEST_MIN_SDK: u32 = 31;

const SOURCES: [&str; 2] = ["java", "kotlin"];

const ENDINGS: [&str; 2] = ["java", "kt"];

const RESOURCES: &str = "resources";

const LIBRARY_MANIFEST: &str =
    "<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\" />\n";

#[derive(Debug, Default)]
pub(crate) struct Targets {
    pub(crate) files: BTreeMap<String, String>,
    pub(crate) unmoved: Vec<Unmoved>,
}

struct Module<'project> {
    android: &'project Android,
    folder: &'project str,
    project: &'project Project,
    has_resources: bool,
}

impl Module<'_> {
    fn path(&self, rel: &str) -> String {
        if self.folder.is_empty() {
            rel.to_owned()
        } else {
            format!("{}/{rel}", self.folder)
        }
    }

    fn note(&self, what: String, next: &str) -> Unmoved {
        Unmoved {
            file: self.project.file.clone(),
            line: None,
            next: next.to_owned(),
            what,
        }
    }
}

pub(crate) fn targets(root: &Path, projects: &[Project]) -> Result<Targets, Error> {
    let modules: Vec<Module<'_>> = projects
        .iter()
        .filter_map(|project| {
            let android = project.android.as_ref()?;
            let folder = project
                .file
                .rsplit_once('/')
                .map_or("", |(folder, _)| folder);
            Some(Module {
                android,
                folder,
                project,
                has_resources: root.join(folder).join("src/main/res").is_dir(),
            })
        })
        .collect();
    let mut targets = Targets::default();
    for module in &modules {
        add(root, module, &modules, &mut targets)?;
    }
    Ok(targets)
}

fn add(
    root: &Path,
    module: &Module<'_>,
    modules: &[Module<'_>],
    targets: &mut Targets,
) -> Result<(), Error> {
    let is_application = module.android.application_id.is_some();
    if !is_application && !module.has_resources {
        return Ok(());
    }
    let manifest = module.path("src/main/AndroidManifest.xml");
    if !root.join(&manifest).is_file() {
        if is_application {
            targets.unmoved.push(module.note(
                format!("there is no {manifest}, so no android_apk was written"),
                "add the manifest and an android_apk",
            ));
            return Ok(());
        }
        let _old = targets.files.insert(manifest, LIBRARY_MANIFEST.to_owned());
    }
    let shared: Vec<String> = modules
        .iter()
        .filter(|other| other.android.application_id.is_none() && other.has_resources)
        .filter(|other| {
            other
                .project
                .module
                .as_ref()
                .is_some_and(|name| module.project.runtime_projects.contains(name))
        })
        .map(|other| format!("//{}:{RESOURCES}", other.folder))
        .collect();
    let mut rules = Vec::new();
    if module.has_resources {
        let mut deps = shared.clone();
        deps.extend(external(module.project));
        rules.push(resources(module.android, &deps));
    }
    let mut loaded = Vec::new();
    if let Some(app_id) = module.android.application_id.as_deref() {
        let mut deps = Vec::new();
        if module.has_resources {
            deps.push(format!(":{RESOURCES}"));
        }
        deps.extend(shared);
        for source in SOURCES {
            let mut packages = BTreeSet::new();
            let folder = module.path(&format!("src/main/{source}"));
            source_packages(root, &folder, &mut packages)
                .map_err(|error| Error::new(format!("{folder}: {error}")))?;
            deps.extend(packages.into_iter().map(|package| format!("//{package}")));
        }
        rules.push(apk(module, app_id, &deps));
        loaded.push("android_apk");
        let min_sdk = module.android.min_sdk.unwrap_or(LOWEST_MIN_SDK);
        if min_sdk < LOWEST_MIN_SDK {
            targets.unmoved.push(module.note(
                format!("minSdk {min_sdk} became {LOWEST_MIN_SDK} in android_apk, its lowest"),
                "the APK does not install on older devices",
            ));
        }
    }
    if module.has_resources {
        loaded.push("android_resources");
    }
    let loaded = loaded
        .iter()
        .map(|name| format!(", {}", quoted(name)))
        .collect::<Vec<_>>()
        .concat();
    let _old = targets.files.insert(
        module.path("BUILD.bazel"),
        format!(
            "load(\"@rules_dx//android:defs.bzl\"{loaded})\n\n{}",
            rules.join("\n")
        ),
    );
    Ok(())
}

fn external(project: &Project) -> BTreeSet<String> {
    project
        .libraries
        .iter()
        .filter(|library| {
            library.runtime && library.classifier.is_none() && library.unresolved.is_none()
        })
        .map(|library| {
            format!(
                "@maven//:{}",
                library
                    .module()
                    .replace(['.', '-', ':', '/', '+', '$'], "_")
            )
        })
        .collect()
}

fn resources(android: &Android, deps: &[String]) -> String {
    let deps = if deps.is_empty() {
        String::new()
    } else {
        format!("    deps = [\n{}    ],\n", listed(deps))
    };
    format!(
        "android_resources(\n    \
         name = \"{RESOURCES}\",\n    \
         custom_package = {},\n    \
         manifest = \"src/main/AndroidManifest.xml\",\n    \
         resource_files = glob([\"src/main/res/**\"]),\n    \
         visibility = [\"//visibility:public\"],\n\
         {deps})\n",
        quoted(&android.namespace)
    )
}

fn apk(module: &Module<'_>, app_id: &str, deps: &[String]) -> String {
    let android = module.android;
    let name = module
        .folder
        .rsplit('/')
        .next()
        .filter(|folder| !folder.is_empty())
        .map_or_else(|| "apk".to_owned(), |folder| format!("{folder}_apk"));
    let min_sdk = android
        .min_sdk
        .unwrap_or(LOWEST_MIN_SDK)
        .max(LOWEST_MIN_SDK);
    let values = [
        ("minSdkVersion", Some(min_sdk.to_string())),
        (
            "targetSdkVersion",
            android.target_sdk.map(|sdk| sdk.to_string()),
        ),
        (
            "versionCode",
            Some(android.version_code.unwrap_or(1).to_string()),
        ),
        ("versionName", android.version_name.clone()),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some(format!("        {}: {},\n", quoted(key), quoted(&value?))))
    .collect::<Vec<_>>()
    .concat();
    let deps = listed(deps);
    format!(
        "android_apk(\n    \
         name = {},\n    \
         app_id = {},\n    \
         custom_package = {},\n    \
         manifest = \"src/main/AndroidManifest.xml\",\n    \
         manifest_values = {{\n{values}    }},\n    \
         min_os = {{\"android\": \"{min_sdk}\"}},\n    \
         deps = [\n{deps}    ],\n\
         )\n",
        quoted(&name),
        quoted(app_id),
        quoted(&android.namespace)
    )
}

fn listed(items: &[String]) -> String {
    items
        .iter()
        .map(|item| format!("        {},\n", quoted(item)))
        .collect::<Vec<_>>()
        .concat()
}

fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

fn source_packages(root: &Path, folder: &str, found: &mut BTreeSet<String>) -> io::Result<()> {
    let entries = match fs::read_dir(root.join(folder)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() {
            source_packages(root, &format!("{folder}/{name}"), found)?;
        } else if Path::new(&name)
            .extension()
            .is_some_and(|ext| ENDINGS.iter().any(|ending| ext == *ending))
        {
            let _new = found.insert(folder.to_owned());
        }
    }
    Ok(())
}
