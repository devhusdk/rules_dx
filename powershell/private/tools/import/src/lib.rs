mod gallery;
mod range;

use core::fmt::Write as _;
use dx_import::{Imported, Request, Unmoved, without_login};
use dx_lock::{Download, Error, HttpFetch};
use dx_psd1::{Table, Value};
use gallery::Release;
use range::Range;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;

const DEPENDENCY_LISTS: &[&str] = &["requirements.psd1", "requiredmodules.psd1"];
const DEPENDENCY_SUFFIX: &str = ".depend.psd1";
const GALLERY: &str = "PSGallery";
const GALLERY_TYPES: &[&str] = &["PSGalleryModule", "PSGalleryNuget", "PSResourceGet"];
const NEWEST: &str = "latest";
const OPTIONS: &str = "PSDependOptions";
const REQUIRED: &str = "RequiredModules";
const ROUNDS: usize = 50;
const COPY: &str =
    "dx takes only modules of the PowerShell Gallery; copy its sources into the repository";
const VERSION: &str =
    "add it to PSGallery.requirements.psd1 with the version from the PowerShell Gallery";

#[derive(Clone, Debug)]
struct Wish {
    by: Option<String>,
    file: String,
    line: u32,
    name: String,
    range: Range,
}

impl Wish {
    fn what(&self) -> String {
        let mut what = format!("{} {}", self.name, self.range)
            .trim_end()
            .to_owned();
        if let Some(by) = &self.by {
            let _written = write!(what, ", which {by} needs");
        }
        what
    }

    fn left(&self, next: String) -> Unmoved {
        Unmoved {
            file: self.file.clone(),
            line: Some(self.line),
            next,
            what: self.what(),
        }
    }
}

#[derive(Default)]
struct Found {
    unmoved: Vec<Unmoved>,
    wishes: Vec<Wish>,
}

impl Found {
    fn leave(&mut self, file: &str, line: u32, what: String, next: &str) {
        self.unmoved.push(Unmoved {
            file: file.to_owned(),
            line: Some(line),
            next: next.to_owned(),
            what,
        });
    }

    fn wish(&mut self, file: &str, line: u32, name: &str, range: Range) {
        self.wishes.push(Wish {
            by: None,
            file: file.to_owned(),
            line,
            name: name.to_owned(),
            range,
        });
    }

    fn listed(&mut self, file: &str, table: &Table) {
        let options = table.get(OPTIONS).and_then(|entry| inner(&entry.value));
        for entry in &table.0 {
            if entry.name.eq_ignore_ascii_case(OPTIONS) {
                continue;
            }
            let own = inner(&entry.value);
            let set = |name: &str| {
                own.and_then(|fields| fields.text(name))
                    .or_else(|| options?.text(name))
            };
            let (prefix, key) = entry
                .name
                .split_once("::")
                .map_or((None, entry.name.as_str()), |(kind, key)| (Some(kind), key));
            let name = own.and_then(|fields| fields.text("Name")).unwrap_or(key);
            let kind = prefix.or_else(|| set("DependencyType"));
            let shown = without_login(name);
            if name.contains('/')
                || kind.is_some_and(|kind| !one_of(GALLERY_TYPES, kind))
                || !is_name(name)
            {
                let kind = kind.map_or_else(String::new, |kind| format!(" ({kind})"));
                self.leave(file, entry.line, format!("{shown}{kind}"), COPY);
                continue;
            }
            let repository = [own, options].into_iter().flatten().find_map(|fields| {
                fields
                    .get("Parameters")
                    .and_then(|found| inner(&found.value))
                    .and_then(|parameters| parameters.text("Repository"))
                    .or_else(|| fields.text("Repository"))
            });
            if let Some(other) = repository.filter(|found| !found.eq_ignore_ascii_case(GALLERY)) {
                let what = format!("{name} from {}", without_login(other));
                self.leave(file, entry.line, what, COPY);
                continue;
            }
            let version = entry
                .value
                .text()
                .or_else(|| own?.text("Version"))
                .unwrap_or_default();
            let range = if version.is_empty() || version.eq_ignore_ascii_case(NEWEST) {
                Some(Range::default())
            } else if version.starts_with(['[', '(']) {
                Range::nuget(version)
            } else {
                Range::exact(version)
            };
            match range {
                Some(range) => self.wish(file, entry.line, name, range),
                None => self.leave(file, entry.line, format!("{name} {version}"), VERSION),
            }
        }
    }

    fn required(&mut self, file: &str, table: &Table, own: &BTreeSet<String>) {
        let Some(modules) = table.get(REQUIRED) else {
            return;
        };
        for (line, module) in modules.items() {
            let fields = inner(module);
            let Some(name) = module.text().or_else(|| fields?.text("ModuleName")) else {
                self.leave(file, line, "a module without a name".to_owned(), VERSION);
                continue;
            };
            if own.contains(&name.to_lowercase()) || name.contains(['/', '\\']) {
                continue;
            }
            let set = |field: &str| fields?.text(field);
            let max = set("MaximumVersion").map(|version| version.replace('*', "999999999"));
            let range = set("RequiredVersion").map_or_else(
                || {
                    let min = set("ModuleVersion");
                    let text = match (min, set("MaximumVersion")) {
                        (Some(low), Some(high)) => format!("{low} to {high}"),
                        (Some(low), None) => format!("{low} or newer"),
                        (None, Some(high)) => format!("up to {high}"),
                        (None, None) => String::new(),
                    };
                    Range::between(min, max.as_deref(), &text)
                },
                Range::exact,
            );
            match range.filter(|_| is_name(name)) {
                Some(range) => self.wish(file, line, name, range),
                None => self.leave(file, line, name.to_owned(), VERSION),
            }
        }
    }
}

fn inner(value: &Value) -> Option<&Table> {
    match value {
        Value::Table(table) => Some(table),
        Value::List(_) | Value::Null | Value::Text(_) | Value::Word(_) => None,
    }
}

fn one_of(names: &[&str], name: &str) -> bool {
    names.iter().any(|known| known.eq_ignore_ascii_case(name))
}

fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
}

#[inline]
pub fn import(request: &Request, download: &dyn Download) -> Result<Imported, Error> {
    let mut lists = Vec::new();
    let mut modules = Vec::new();
    let mut own = BTreeSet::new();
    for file in &request.files {
        let failed = |why: &str| Error::new(format!("{file}: {why}"));
        let bytes =
            fs::read(request.root.join(file)).map_err(|error| failed(&error.to_string()))?;
        let text = dx_psd1::decoded(&bytes);
        let base = file.rsplit('/').next().unwrap_or(file).to_lowercase();
        let list = DEPENDENCY_LISTS.contains(&base.as_str()) || base.ends_with(DEPENDENCY_SUFFIX);
        let table = match dx_psd1::parse(&text) {
            Ok(table) => table,
            Err(error) if list || text.contains(REQUIRED) => {
                return Err(failed(&error.to_string()));
            }
            Err(_) => continue,
        };
        if list {
            lists.push((file, table));
        } else {
            let _new = own.insert(base.trim_end_matches(".psd1").to_owned());
            modules.push((file, table));
        }
    }
    let mut found = Found::default();
    for (file, table) in &lists {
        found.listed(file, table);
    }
    for (file, table) in &modules {
        found.required(file, table, &own);
    }
    let (taken, disagreed) = resolved(&found.wishes, download)?;
    found.unmoved.extend(disagreed);
    Ok(Imported {
        manifest: manifest(&taken),
        unmoved: found.unmoved,
        ..Imported::default()
    })
}

fn resolved(
    asked: &[Wish],
    download: &dyn Download,
) -> Result<(BTreeMap<String, String>, Vec<Unmoved>), Error> {
    let mut known: BTreeMap<String, Vec<Release>> = BTreeMap::new();
    let mut last: BTreeMap<String, Option<usize>> = BTreeMap::new();
    let mut wishes = by_name(asked.iter().cloned());
    for _ in 0..ROUNDS {
        for (key, wanted) in &wishes {
            if let (false, Some(wish)) = (known.contains_key(key), wanted.first()) {
                let releases = gallery::releases(download, &wish.name)?;
                drop(known.insert(key.clone(), releases));
            }
        }
        let picks: BTreeMap<String, Option<usize>> = wishes
            .iter()
            .map(|(key, wanted)| {
                let releases = known.get(key).map_or(&[][..], Vec::as_slice);
                (key.clone(), pick(wanted, releases))
            })
            .collect();
        if picks == last {
            return Ok(outcome(&wishes, &known, &picks));
        }
        let needed = picks.iter().filter_map(|(key, at)| {
            let release = known.get(key)?.get((*at)?)?;
            let parent = wishes.get(key)?.first()?;
            Some(release.needs.iter().map(move |(name, range)| Wish {
                by: Some(format!("{} {}", release.name, release.text)),
                name: name.clone(),
                range: range.clone(),
                ..parent.clone()
            }))
        });
        wishes = by_name(asked.iter().cloned().chain(needed.flatten()));
        last = picks;
    }
    Err(Error::new(
        "the modules need versions of each other that never settle",
    ))
}

fn by_name(wishes: impl Iterator<Item = Wish>) -> BTreeMap<String, Vec<Wish>> {
    let mut named: BTreeMap<String, Vec<Wish>> = BTreeMap::new();
    for wish in wishes {
        named
            .entry(wish.name.to_lowercase())
            .or_default()
            .push(wish);
    }
    named
}

fn pick(wishes: &[Wish], releases: &[Release]) -> Option<usize> {
    let newest = |allowed: &dyn Fn(&Release) -> bool| {
        releases
            .iter()
            .enumerate()
            .filter(|(_, release)| allowed(release))
            .max_by(|(_, left), (_, right)| left.version.cmp(&right.version))
            .map(|(at, _)| at)
    };
    let current = |release: &Release| release.listed && !release.version.is_prerelease();
    let direct = || wishes.iter().filter(|wish| wish.by.is_none());
    let pinned = |release: &Release, wish: &Wish| wish.range.pin() == Some(&release.version);
    newest(&|release| direct().any(|wish| pinned(release, wish)))
        .or_else(|| {
            newest(&|release| {
                current(release)
                    && wishes
                        .iter()
                        .all(|wish| wish.range.allows(&release.version))
            })
        })
        .or_else(|| {
            newest(&|release| {
                current(release)
                    && direct().next().is_some()
                    && direct().all(|wish| wish.range.allows(&release.version))
            })
        })
        .or_else(|| {
            newest(&|release| {
                wishes.iter().any(|wish| {
                    pinned(release, wish)
                        || (current(release) && wish.range.allows(&release.version))
                })
            })
        })
}

fn outcome(
    wishes: &BTreeMap<String, Vec<Wish>>,
    known: &BTreeMap<String, Vec<Release>>,
    picks: &BTreeMap<String, Option<usize>>,
) -> (BTreeMap<String, String>, Vec<Unmoved>) {
    let mut taken = BTreeMap::new();
    let mut unmoved = Vec::new();
    for (key, wanted) in wishes {
        let releases = known.get(key).map_or(&[][..], Vec::as_slice);
        let release = picks
            .get(key)
            .copied()
            .flatten()
            .and_then(|at| releases.get(at));
        for wish in wanted {
            let next = match release {
                Some(release) if wish.range.allows(&release.version) => continue,
                Some(release) => format!("the import took {}", release.text),
                None if releases.is_empty() => "the PowerShell Gallery does not have it; nothing to do if it comes with PowerShell, otherwise copy its sources into the repository".to_owned(),
                None => VERSION.to_owned(),
            };
            unmoved.push(wish.left(next));
        }
        if let Some(release) = release {
            drop(taken.insert(release.name.clone(), release.text.clone()));
        }
    }
    (taken, unmoved)
}

fn manifest(taken: &BTreeMap<String, String>) -> String {
    if taken.is_empty() {
        return String::new();
    }
    let mut text = "@{\n".to_owned();
    for (name, version) in taken {
        let quote = if name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            ""
        } else {
            "'"
        };
        let _written = writeln!(text, "    {quote}{name}{quote} = '{version}'");
    }
    text.push_str("}\n");
    text
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_import::run_process("powershell_import", args, |request| {
        import(request, &HttpFetch::new())
    })
}
