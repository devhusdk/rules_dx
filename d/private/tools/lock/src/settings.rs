use dx_platforms::HOST_PLATFORMS;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::OnceLock;

pub(crate) type Picks = BTreeMap<String, BTreeMap<&'static str, String>>;

type Fields = BTreeMap<&'static str, Vec<String>>;

const LANGUAGE: &str = "d";

const COMPILER: &str = "ldc";

const UNITS: &[&[&str]] = &[
    &["deps"],
    &["exclude", "srcs"],
    &["imports"],
    &["libs"],
    &["linkopts"],
    &["string_imports"],
    &["versions"],
];

const LINUX_LIBS: &[&str] = &["c", "dl", "m", "pthread", "resolv", "rt", "util"];

const MACOS_LIBS: &[&str] = &[
    "System", "c", "c++", "charset", "dl", "iconv", "m", "objc", "pthread", "resolv",
];

const WINDOWS_LIBS: &[&str] = &[
    "advapi32", "bcrypt", "comctl32", "comdlg32", "crypt32", "d3d11", "d3d9", "dbghelp", "dnsapi",
    "dsound", "dwmapi", "dxgi", "dxguid", "gdi32", "gdiplus", "glu32", "hid", "imm32", "iphlpapi",
    "kernel32", "mpr", "msimg32", "mswsock", "ncrypt", "netapi32", "ntdll", "odbc32", "ole32",
    "oleacc", "oleaut32", "opengl32", "powrprof", "psapi", "rpcrt4", "secur32", "setupapi",
    "shell32", "shlwapi", "urlmon", "user32", "userenv", "usp10", "uuid", "uxtheme", "version",
    "winhttp", "wininet", "winmm", "winspool", "ws2_32", "wsock32", "wtsapi32",
];

pub(crate) fn platforms() -> &'static [&'static str] {
    static ALL: OnceLock<Vec<&'static str>> = OnceLock::new();
    ALL.get_or_init(|| {
        let supported = dx_families::platforms(LANGUAGE);
        HOST_PLATFORMS
            .iter()
            .copied()
            .filter(|platform| supported.iter().any(|name| name == platform))
            .collect()
    })
}

pub(crate) struct Recipe<'input> {
    pub(crate) files: &'input [String],
    pub(crate) manifest: &'input Value,
    pub(crate) name: &'input str,
    pub(crate) picked: &'input BTreeMap<&'static str, String>,
    pub(crate) root: String,
}

pub(crate) struct Layout {
    pub(crate) extra: BTreeMap<String, Value>,
    pub(crate) modules: BTreeSet<String>,
}

struct Sources {
    dirs: Vec<String>,
    exclude: BTreeSet<String>,
    files: Vec<String>,
}

impl Sources {
    fn compiles(&self, member: &str) -> bool {
        !self.exclude.contains(member)
            && (self
                .dirs
                .iter()
                .any(|dir| has_extension(member, "d") && member.starts_with(&dir_prefix(dir)))
                || self
                    .files
                    .iter()
                    .any(|file| is_module(member) && glob_matches(file, member)))
    }

    fn globs(&self, members: &[String]) -> Vec<String> {
        self.dirs
            .iter()
            .map(|dir| dir_prefix(dir))
            .filter(|prefix| {
                members
                    .iter()
                    .any(|file| has_extension(file, "d") && file.starts_with(prefix))
            })
            .map(|prefix| format!("{prefix}**/*.d"))
            .chain(self.files.iter().cloned())
            .collect()
    }
}

impl Recipe<'_> {
    fn default_dirs(&self, dirs: &[&str]) -> Vec<String> {
        dirs.iter()
            .filter_map(|dir| package_path(&self.root, dir).ok())
            .filter(|dir| {
                let prefix = dir_prefix(dir);
                self.files.iter().any(|file| file.starts_with(&prefix))
            })
            .collect()
    }

    fn dirs(
        &self,
        layers: &[&Value],
        key: &str,
        platform: &str,
        default: &[&str],
    ) -> Result<Vec<String>, String> {
        let mut dirs = if self.manifest.get(key).is_some() {
            Vec::new()
        } else {
            self.default_dirs(default)
        };
        extend(&mut dirs, self.paths(layers, key, platform)?);
        Ok(dirs)
    }

    fn fields(
        &self,
        platform: &'static str,
        modules: &mut BTreeSet<String>,
    ) -> Result<Fields, String> {
        let layers = layers(self.manifest, platform, self.picked.get(platform), false);
        let kind = layers
            .iter()
            .rev()
            .find_map(|layer| layer.get("targetType"))
            .and_then(Value::as_str);
        let mut fields = Fields::new();
        let mut versions = Vec::new();
        extend(&mut versions, strings(&layers, "versions", platform));
        let _versions = fields.insert("versions", versions);
        let links = links(
            platform,
            &strings(&layers, "libs", platform),
            strings(&layers, "lflags", platform),
        );
        let _linkopts = fields.insert("linkopts", links.options);
        let _libs = fields.insert("libs", links.libs);
        if kind == Some("none") {
            return Ok(fields);
        }
        let sources = self.sources(&layers, platform)?;
        let mut imports = self.dirs(&layers, "importPaths", platform, &["source", "src"])?;
        if imports.is_empty() {
            imports.clone_from(&sources.dirs);
        }
        for dir in &imports {
            let prefix = dir_prefix(dir);
            modules.extend(
                self.files
                    .iter()
                    .filter(|file| has_extension(file, "di") || sources.compiles(file))
                    .filter_map(|file| module_name(file.strip_prefix(&prefix)?)),
            );
        }
        let string_imports = self.dirs(&layers, "stringImportPaths", platform, &["views"])?;
        let _srcs = fields.insert("srcs", sources.globs(self.files));
        let _exclude = fields.insert("exclude", sources.exclude.into_iter().collect());
        let _imports = fields.insert("imports", imports);
        let _string_imports = fields.insert("string_imports", string_imports);
        Ok(fields)
    }

    pub(crate) fn layout(
        &self,
        deps: &BTreeMap<&'static str, Vec<String>>,
    ) -> Result<Layout, String> {
        let mut modules = BTreeSet::new();
        let mut fields_by_platform: BTreeMap<&'static str, Fields> = BTreeMap::new();
        for &platform in platforms() {
            let mut fields = self.fields(platform, &mut modules)?;
            let _deps = fields.insert("deps", deps.get(platform).cloned().unwrap_or_default());
            let _fields = fields_by_platform.insert(platform, fields);
        }
        let has = |key: &str| {
            fields_by_platform
                .values()
                .any(|fields| fields.get(key).is_some_and(|values| !values.is_empty()))
        };
        if has("srcs") && modules.is_empty() {
            let _name = modules.insert(self.name.to_owned());
        }
        let builds = fields_by_platform
            .values()
            .any(|fields| fields.contains_key("srcs"));
        if builds && !has("srcs") && !has("imports") {
            return Err(
                "has no sourcePaths or sourceFiles in its recipe and no source or src directory"
                    .to_owned(),
            );
        }
        let mut library = library(fields_by_platform);
        if is_configurable(self.manifest) {
            let _marker = library.insert("configurable".to_owned(), json!(true));
        }
        Ok(Layout {
            extra: BTreeMap::from([("d_library".to_owned(), Value::Object(library))]),
            modules,
        })
    }

    fn main_files(&self, source_dirs: &[String]) -> Result<BTreeSet<String>, String> {
        let configurations = configurations(self.manifest);
        let mut mains = BTreeSet::new();
        for file in core::iter::once(self.manifest)
            .chain(configurations)
            .filter_map(|layer| layer.get("mainSourceFile")?.as_str())
        {
            let _main = mains.insert(package_path(&self.root, file)?);
        }
        let kind = self.manifest.get("targetType").and_then(Value::as_str);
        if configurations.is_empty() && matches!(kind, None | Some("autodetect")) {
            let package = self.name.rsplit('.').next().unwrap_or(self.name);
            mains.extend(
                source_dirs
                    .iter()
                    .rev()
                    .flat_map(|dir| {
                        let prefix = dir_prefix(dir);
                        [
                            format!("{prefix}app.d"),
                            format!("{prefix}main.d"),
                            format!("{prefix}{package}/main.d"),
                            format!("{prefix}{package}/app.d"),
                        ]
                    })
                    .find(|file| self.files.contains(file)),
            );
        }
        Ok(mains)
    }

    fn paths(&self, layers: &[&Value], key: &str, platform: &str) -> Result<Vec<String>, String> {
        strings(layers, key, platform)
            .iter()
            .map(|path| package_path(&self.root, path))
            .collect()
    }

    fn sources(&self, layers: &[&Value], platform: &str) -> Result<Sources, String> {
        let dirs = self.dirs(layers, "sourcePaths", platform, &["source", "src"])?;
        let mut files = self.paths(layers, "sourceFiles", platform)?;
        files.retain(|file| is_module(file));
        let mains = self.main_files(&dirs)?;
        let patterns = self.paths(layers, "excludedSourceFiles", platform)?;
        let all = Sources {
            exclude: BTreeSet::new(),
            dirs,
            files,
        };
        let exclude = self
            .files
            .iter()
            .filter(|file| {
                all.compiles(file)
                    && (patterns.iter().any(|pattern| glob_matches(pattern, file))
                        || (mains.contains(*file) && !all.files.contains(file)))
            })
            .cloned()
            .collect();
        Ok(Sources { exclude, ..all })
    }
}

fn library(mut platforms: BTreeMap<&'static str, Fields>) -> Map<String, Value> {
    let mut library = Map::new();
    for unit in UNITS {
        let values = |fields: &Fields| -> Vec<Vec<String>> {
            unit.iter()
                .map(|key| fields.get(key).cloned().unwrap_or_default())
                .collect()
        };
        let mut seen: Vec<Vec<Vec<String>>> = platforms.values().map(values).collect();
        seen.dedup();
        let [same] = seen.as_slice() else {
            continue;
        };
        for (key, items) in unit.iter().zip(same) {
            if !items.is_empty() && *key != "deps" {
                let _field = library.insert((*key).to_owned(), json!(items));
            }
        }
        for fields in platforms.values_mut() {
            fields.retain(|key, _| !unit.contains(key));
        }
    }
    let mut groups: Vec<(Vec<&str>, Fields)> = Vec::new();
    for (platform, mut fields) in platforms {
        fields.retain(|_, items| !items.is_empty());
        if fields.is_empty() {
            continue;
        }
        match groups.iter_mut().find(|group| group.1 == fields) {
            Some(group) => group.0.push(platform),
            None => groups.push((vec![platform], fields)),
        }
    }
    if !groups.is_empty() {
        let settings: Vec<Value> = groups
            .into_iter()
            .map(|(names, fields)| {
                let mut setting: Map<String, Value> = fields
                    .into_iter()
                    .map(|(key, items)| (key.to_owned(), json!(items)))
                    .collect();
                let _platforms = setting.insert("platforms".to_owned(), json!(names));
                Value::Object(setting)
            })
            .collect();
        let _settings = library.insert("settings".to_owned(), json!(settings));
    }
    library
}

fn is_configurable(manifest: &Value) -> bool {
    !configurations(manifest).is_empty() || manifest.get("subConfigurations").is_some()
}

pub(crate) fn configurations(manifest: &Value) -> &[Value] {
    manifest
        .get("configurations")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn configuration_name(configuration: &Value) -> Option<&str> {
    configuration.get("name")?.as_str()
}

pub(crate) fn has_configuration(manifest: &Value, name: &str) -> bool {
    configurations(manifest)
        .iter()
        .any(|configuration| configuration_name(configuration) == Some(name))
}

pub(crate) fn layers<'recipe>(
    manifest: &'recipe Value,
    platform: &str,
    picked: Option<&String>,
    is_root: bool,
) -> Vec<&'recipe Value> {
    let mut usable = configurations(manifest).iter().filter(|configuration| {
        configuration
            .get("platforms")
            .and_then(Value::as_array)
            .is_none_or(|platforms| {
                platforms.is_empty()
                    || platforms
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|suffix| suffix_matches(suffix, platform))
            })
    });
    let by_name = picked.and_then(|name| {
        usable
            .clone()
            .find(|configuration| configuration_name(configuration) == Some(name))
    });
    let configuration = by_name.or_else(|| {
        usable.find(|configuration| {
            is_root || configuration.get("targetType").and_then(Value::as_str) != Some("executable")
        })
    });
    core::iter::once(manifest).chain(configuration).collect()
}

pub(crate) fn sub_configurations(layers: &[&Value]) -> BTreeMap<String, String> {
    let mut picks = BTreeMap::new();
    for layer in layers {
        for (name, configuration) in layer
            .get("subConfigurations")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            if let Some(text) = configuration.as_str() {
                let _outer = picks.insert(name.clone(), text.to_owned());
            }
        }
    }
    picks
}

fn suffix_matches(suffix: &str, platform: &str) -> bool {
    let (os, cpu) = platform.split_once('_').unwrap_or((platform, ""));
    let systems: &[&str] = match os {
        "linux" => &["posix", "linux"],
        "macos" => &["posix", "osx", "darwin"],
        _ => &["windows"],
    };
    let machine = if cpu == "arm64" { "aarch64" } else { cpu };
    let mut parts = suffix.split('-').filter(|part| !part.is_empty()).peekable();
    let _system = parts.next_if(|part| systems.contains(part));
    let _machine = parts.next_if(|part| *part == machine);
    let _compiler = parts.next_if(|part| *part == COMPILER);
    parts.next().is_none()
}

fn strings(layers: &[&Value], key: &str, platform: &str) -> Vec<String> {
    layers
        .iter()
        .filter_map(|layer| layer.as_object())
        .flatten()
        .filter(|(name, _)| {
            name.strip_prefix(key).is_some_and(|suffix| {
                suffix.is_empty() || suffix.starts_with('-') && suffix_matches(suffix, platform)
            })
        })
        .filter_map(|(_, value)| value.as_array())
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn extend(items: &mut Vec<String>, more: Vec<String>) {
    for item in more {
        if !items.contains(&item) {
            items.push(item);
        }
    }
}

#[derive(Default)]
struct Links {
    libs: Vec<String>,
    options: Vec<String>,
}

impl Links {
    fn add(&mut self, platform: &str, lib: &str) {
        if let Some(option) = system_library(platform, lib) {
            extend(&mut self.options, vec![option]);
        } else if let Some(name) = library_name(lib) {
            extend(&mut self.libs, vec![name.to_owned()]);
        }
    }
}

fn links(platform: &str, libs: &[String], lflags: Vec<String>) -> Links {
    let is_windows = platform.starts_with("windows");
    let mut links = Links::default();
    for lib in libs {
        links.add(platform, lib);
    }
    let mut flags = lflags.into_iter();
    while let Some(first) = flags.next() {
        let flag = if matches!(first.as_str(), "-framework" | "-rpath") {
            let Some(value) = flags.next() else {
                break;
            };
            format!("{first},{value}")
        } else {
            first
        };
        let option = if let Some(lib) = flag.strip_prefix("-l") {
            links.add(platform, lib);
            None
        } else if flag.contains('$') || flag.starts_with("-L") || flag.starts_with("/LIBPATH") {
            None
        } else if is_windows {
            flag.starts_with('/').then_some(flag)
        } else {
            flag.starts_with('-').then(|| format!("-Wl,{flag}"))
        };
        extend(&mut links.options, option.into_iter().collect());
    }
    links
}

fn library_name(lib: &str) -> Option<&str> {
    let name = lib.strip_prefix(':').map_or(lib, |file| {
        let file = file.strip_prefix("lib").unwrap_or(file);
        file.split_once(".so")
            .map_or_else(|| file.strip_suffix(".a").unwrap_or(file), |(name, _)| name)
    });
    let name = name.strip_suffix(".lib").unwrap_or(name);
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "+-._".contains(letter);
    (!name.is_empty() && name.chars().all(is_plain)).then_some(name)
}

fn system_library(platform: &str, lib: &str) -> Option<String> {
    if platform.starts_with("windows") {
        let name = lib.to_ascii_lowercase();
        let base = name.strip_suffix(".lib").unwrap_or(&name);
        return WINDOWS_LIBS
            .contains(&base)
            .then(|| format!("/DEFAULTLIB:{base}.lib"));
    }
    let known = if platform.starts_with("macos") {
        MACOS_LIBS
    } else {
        LINUX_LIBS
    };
    known.contains(&lib).then(|| format!("-l{lib}"))
}

fn is_module(file: &str) -> bool {
    has_extension(file, "d") || has_extension(file, "di")
}

fn has_extension(file: &str, wanted: &str) -> bool {
    Path::new(file)
        .extension()
        .is_some_and(|extension| extension == wanted)
}

fn module_name(path: &str) -> Option<String> {
    let stem = path
        .strip_suffix(".d")
        .or_else(|| path.strip_suffix(".di"))?;
    let module = stem.strip_suffix("/package").unwrap_or(stem);
    Some(module.replace('/', "."))
}

fn glob_matches(pattern: &str, path: &str) -> bool {
    let letters: Vec<char> = path.chars().collect();
    let mut ends = BTreeSet::from([0_usize]);
    for wanted in pattern.chars() {
        ends = if wanted == '*' {
            ends.first()
                .map_or_else(BTreeSet::new, |first| (*first..=letters.len()).collect())
        } else {
            ends.into_iter()
                .filter(|end| {
                    letters
                        .get(*end)
                        .is_some_and(|letter| wanted == '?' || *letter == wanted)
                })
                .map(|end| end.saturating_add(1))
                .collect()
        };
    }
    ends.contains(&letters.len())
}

pub(crate) fn package_path(root: &str, path: &str) -> Result<String, String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in root.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(format!("{path} is outside the package"));
                }
            }
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        return Ok(".".to_owned());
    }
    Ok(parts.join("/"))
}

fn dir_prefix(dir: &str) -> String {
    if dir == "." {
        String::new()
    } else {
        format!("{dir}/")
    }
}
