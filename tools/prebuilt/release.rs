use core::time::Duration;
use dx_digest::{sha256_file_hex, sha256_hex, sha256sum_line};
use dx_process_core::capture::{self, run_captured, run_checked};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::iter;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const REGISTRY: &str = include_str!(env!("DX_PREBUILT_REGISTRY"));

const PINS: &str = "cli/prebuilt/prebuilt.json";

const SIDECARS: [&str; 3] = [".SOURCE", ".source.tar.gz", ".licenses.tar.gz"];

const BUILT_FOR: &str =
    "Prebuilt tool binaries with their sources and licence texts, first built for ";

const COMMIT_MESSAGE: &str = "prebuilt: pin the tool releases this commit builds";

const COMMITTER: [&str; 4] = [
    "-c",
    "user.name=github-actions[bot]",
    "-c",
    "user.email=41898282+github-actions[bot]@users.noreply.github.com",
];

const TIMEOUT: Duration = Duration::from_mins(30);

const USAGE: &str = "usage: release upload --assets DIR --repo OWNER/NAME --built-for SOURCE [--push BRANCH] [--publish SHA]
       release publish --repo OWNER/NAME --target SHA
       release distdir --repo OWNER/NAME --dir DIR --rc FILE
       release prune --repo OWNER/NAME --built-for SOURCE
       release verify --assets DIR --manifest FILE";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Asset {
    key: String,
    name: String,
    tool: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Pin {
    key: Option<String>,
    release: String,
    sha256: BTreeMap<String, String>,
}

type Pins = BTreeMap<String, Pin>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct PinFile {
    tools: Pins,
    urls: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Release {
    assets: BTreeSet<String>,
    body: String,
    draft: bool,
}

type Releases = BTreeMap<String, Release>;

#[derive(Debug, Default)]
struct ToolBuilds {
    binaries: Vec<(String, String)>,
    keys: BTreeSet<Option<String>>,
    sha256: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
struct Built {
    files: BTreeMap<String, Vec<PathBuf>>,
    pins: Pins,
}

trait GitHub {
    fn releases(&mut self) -> Result<Releases, String>;
    fn create(&mut self, tag: &str, notes: &str, files: &[PathBuf]) -> Result<(), String>;
    fn upload(&mut self, tag: &str, files: &[PathBuf]) -> Result<(), String>;
    fn publish(&mut self, tag: &str, target: &str) -> Result<(), String>;
    fn download(&mut self, tag: &str, names: &[String], dir: &Path) -> Result<(), String>;
    fn delete(&mut self, tag: &str) -> Result<(), String>;
    fn open_pins(&mut self) -> Result<Vec<String>, String>;
}

fn parse_registry(text: &str) -> Result<Vec<Asset>, String> {
    text.lines()
        .map(
            |line| match line.split(' ').collect::<Vec<_>>().as_slice() {
                [tool, key, name] => Ok(Asset {
                    key: (*key).to_owned(),
                    name: (*name).to_owned(),
                    tool: (*tool).to_owned(),
                }),
                _ => Err(format!("registry: bad line {line:?}")),
            },
        )
        .collect()
}

fn parse_pins(text: &str) -> Result<PinFile, String> {
    let bad = |what: &str| format!("{PINS}: {what}");
    let value: Value = serde_json::from_str(text).map_err(|err| bad(&err.to_string()))?;
    let urls = value
        .get("urls")
        .and_then(Value::as_array)
        .and_then(|urls| {
            urls.iter()
                .map(|url| url.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        })
        .ok_or_else(|| bad("urls is not a list of strings"))?;
    let tools = value
        .get("tools")
        .and_then(Value::as_object)
        .ok_or_else(|| bad("tools is not an object"))?
        .iter()
        .map(|(tool, entry)| {
            let release = entry.get("release").and_then(Value::as_str);
            let sha256 = entry.get("sha256").and_then(Value::as_object);
            let key = entry.get("key").map(Value::as_str);
            let (Some(release), Some(sha256), None | Some(Some(_))) = (release, sha256, key) else {
                return Err(bad(&format!(
                    "{tool} takes a release, a sha256 object and an optional key string"
                )));
            };
            let sha256 = sha256
                .iter()
                .map(|(platform, sha)| {
                    sha.as_str()
                        .map(|sha| (platform.clone(), sha.to_owned()))
                        .ok_or_else(|| bad(&format!("{tool} {platform} is not a string")))
                })
                .collect::<Result<_, _>>()?;
            Ok((
                tool.clone(),
                Pin {
                    key: key.flatten().map(str::to_owned),
                    release: release.to_owned(),
                    sha256,
                },
            ))
        })
        .collect::<Result<_, _>>()?;
    Ok(PinFile { tools, urls })
}

fn render_pins(pins: &PinFile) -> String {
    let tools: Map<String, Value> = pins
        .tools
        .iter()
        .map(|(tool, pin)| {
            let sha256: Map<String, Value> = pin
                .sha256
                .iter()
                .map(|(key, sha)| (key.clone(), Value::from(sha.as_str())))
                .collect();
            let mut entry = Map::new();
            if let Some(key) = &pin.key {
                drop(entry.insert("key".to_owned(), Value::from(key.as_str())));
            }
            drop(entry.insert("release".to_owned(), Value::from(pin.release.as_str())));
            drop(entry.insert("sha256".to_owned(), Value::Object(sha256)));
            (tool.clone(), Value::Object(entry))
        })
        .collect();
    let file = Map::from_iter([
        ("tools".to_owned(), Value::Object(tools)),
        ("urls".to_owned(), Value::from(pins.urls.clone())),
    ]);
    let text = serde_json::to_string_pretty(&Value::Object(file)).unwrap_or_default();
    format!("{text}\n")
}

fn release_name(tool: &str, binaries: &[(String, String)]) -> String {
    let mut lines: Vec<String> = binaries
        .iter()
        .map(|(sha, name)| sha256sum_line(sha, name))
        .collect();
    lines.sort();
    let digest = sha256_hex(lines.concat().as_bytes());
    format!("prebuilt-{tool}-{}", digest.get(..12).unwrap_or_default())
}

fn unlicensed(manifest: &str) -> Vec<&str> {
    manifest
        .lines()
        .filter_map(|line| line.strip_prefix("unlicensed "))
        .collect()
}

fn manifest_key(manifest: &str) -> Option<String> {
    manifest
        .lines()
        .find_map(|line| line.strip_prefix("key "))
        .map(str::to_owned)
}

fn built(registry: &[Asset], dir: &Path) -> Result<Built, String> {
    let mut errors = Vec::new();
    let mut found: BTreeMap<&str, ToolBuilds> = BTreeMap::new();
    let mut result = Built::default();
    for asset in registry {
        let binary = dir.join(&asset.name);
        let files: Vec<PathBuf> = iter::once(binary.clone())
            .chain(SIDECARS.map(|suffix| dir.join(format!("{}{suffix}", asset.name))))
            .collect();
        let missing: Vec<String> = files
            .iter()
            .filter(|file| !file.is_file())
            .map(|file| file.display().to_string())
            .collect();
        if !missing.is_empty() {
            errors.push(format!("not built: {}", missing.join(", ")));
            continue;
        }
        let manifest = dir.join(format!("{}.SOURCE", asset.name));
        let text = fs::read_to_string(&manifest)
            .map_err(|err| format!("{}: {err}", manifest.display()))?;
        let repos = unlicensed(&text);
        if !repos.is_empty() {
            errors.push(format!(
                "{}: no licence text for {}",
                manifest.display(),
                repos.join(", ")
            ));
        }
        let sha = sha256_file_hex(&binary).map_err(|err| format!("{}: {err}", binary.display()))?;
        let builds = found.entry(&asset.tool).or_default();
        builds.binaries.push((sha.clone(), asset.name.clone()));
        let _new = builds.keys.insert(manifest_key(&text));
        drop(builds.sha256.insert(asset.key.clone(), sha));
        result
            .files
            .entry(asset.tool.clone())
            .or_default()
            .extend(files);
    }
    for (tool, builds) in &found {
        if builds.keys.len() > 1 {
            errors.push(format!(
                "{tool}: the SOURCE manifests of its binaries name different keys"
            ));
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    for (
        tool,
        ToolBuilds {
            binaries,
            keys,
            sha256,
        },
    ) in found
    {
        let release = release_name(tool, &binaries);
        let key = keys.into_iter().next().flatten();
        drop(result.pins.insert(
            tool.to_owned(),
            Pin {
                key,
                release,
                sha256,
            },
        ));
    }
    Ok(result)
}

fn verify(registry: &[Asset], built: &Built, pins: &Pins) -> Result<String, String> {
    let mut errors = Vec::new();
    for (tool, pinned) in pins {
        let rebuilt = built.pins.get(tool);
        let keys: BTreeSet<&String> = pinned
            .sha256
            .keys()
            .chain(rebuilt.into_iter().flat_map(|pin| pin.sha256.keys()))
            .collect();
        for key in keys {
            let want = pinned.sha256.get(key).map_or("none", String::as_str);
            let got = rebuilt
                .and_then(|pin| pin.sha256.get(key))
                .map_or("none", String::as_str);
            if want != got {
                errors.push(format!(
                    "{tool} {key}: {PINS} pins sha256 {want}, the rebuild built sha256 {got}"
                ));
            }
        }
        if let Some(rebuilt) = rebuilt
            && pinned.key != rebuilt.key
        {
            errors.push(format!(
                "{tool}: {PINS} pins key {}, the rebuild built key {}",
                pinned.key.as_deref().unwrap_or("none"),
                rebuilt.key.as_deref().unwrap_or("none")
            ));
        }
        if let Some(rebuilt) = rebuilt
            && pinned.sha256 == rebuilt.sha256
            && pinned.release != rebuilt.release
        {
            errors.push(format!(
                "{tool}: {PINS} pins release {}, the rebuild names it {}",
                pinned.release, rebuilt.release
            ));
        }
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    Ok(registry
        .iter()
        .filter_map(|asset| {
            let sha = pins.get(&asset.tool)?.sha256.get(&asset.key)?;
            Some(sha256sum_line(sha, &asset.name))
        })
        .collect())
}

fn built_for(source: &str) -> String {
    format!("{BUILT_FOR}{source}.")
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn upload(gh: &mut dyn GitHub, built: &Built, notes: &str) -> Result<(), String> {
    let releases = gh.releases()?;
    for (tool, pin) in &built.pins {
        let files = built.files.get(tool).cloned().unwrap_or_default();
        match releases.get(&pin.release) {
            None => gh.create(&pin.release, notes, &files)?,
            Some(release) => {
                let missing: Vec<PathBuf> = files
                    .into_iter()
                    .filter(|file| !release.assets.contains(&file_name(file)))
                    .collect();
                if !missing.is_empty() {
                    gh.upload(&pin.release, &missing)?;
                }
            }
        }
    }
    Ok(())
}

fn publish(gh: &mut dyn GitHub, pins: &Pins, target: &str) -> Result<Vec<String>, String> {
    let releases = gh.releases()?;
    let mut published = Vec::new();
    for pin in pins.values() {
        match releases.get(&pin.release) {
            None => {
                return Err(format!(
                    "{PINS} names release {}, which does not exist",
                    pin.release
                ));
            }
            Some(release) if release.draft => {
                gh.publish(&pin.release, target)?;
                published.push(pin.release.clone());
            }
            Some(_) => {}
        }
    }
    Ok(published)
}

fn distdir(
    gh: &mut dyn GitHub,
    registry: &[Asset],
    pins: &Pins,
    dir: &Path,
) -> Result<Vec<String>, String> {
    if pins.is_empty() {
        return Ok(Vec::new());
    }
    let releases = gh.releases()?;
    let mut downloaded = Vec::new();
    for (tool, pin) in pins {
        let release = releases.get(&pin.release).ok_or_else(|| {
            format!(
                "{PINS} names release {}, which this token cannot see; reading a draft takes contents: write",
                pin.release
            )
        })?;
        if !release.draft {
            continue;
        }
        let names: Vec<String> = registry
            .iter()
            .filter(|asset| &asset.tool == tool && pin.sha256.contains_key(&asset.key))
            .map(|asset| asset.name.clone())
            .collect();
        gh.download(&pin.release, &names, dir)?;
        downloaded.push(pin.release.clone());
    }
    Ok(downloaded)
}

fn prune(gh: &mut dyn GitHub, notes: &str) -> Result<Vec<String>, String> {
    let mut referenced = BTreeSet::new();
    for text in gh.open_pins()? {
        referenced.extend(
            parse_pins(&text)?
                .tools
                .into_values()
                .map(|pin| pin.release),
        );
    }
    let mut deleted = Vec::new();
    for (tag, release) in gh.releases()? {
        if release.draft && release.body == notes && !referenced.contains(&tag) {
            gh.delete(&tag)?;
            deleted.push(tag);
        }
    }
    Ok(deleted)
}

fn git(dir: &Path, args: &[&str]) -> Command {
    let mut command = capture::git(dir);
    let _args: &mut Command = command.args(args);
    command
}

fn checked(mut command: Command) -> Result<String, String> {
    run_checked(&mut command, TIMEOUT)
        .map(|captured| captured.stdout_text())
        .map_err(|err| err.to_string())
}

fn push(dir: &Path, branch: &str) -> Result<bool, String> {
    let mut diff = git(dir, &["diff", "--quiet", "--", PINS]);
    let unchanged = run_captured(&mut diff, TIMEOUT)
        .map_err(|err| err.to_string())?
        .code
        == Some(0);
    if unchanged {
        return Ok(false);
    }
    let commit = ["commit", "--quiet", "--message", COMMIT_MESSAGE, "--", PINS];
    let _committed = checked(git(dir, &[&COMMITTER[..], &commit].concat()))?;
    let _fetched = checked(git(
        dir,
        &[
            "fetch",
            "--quiet",
            "origin",
            &format!("refs/heads/{branch}"),
        ],
    ))?;
    let rebase = ["rebase", "--quiet", "--onto", "FETCH_HEAD", "HEAD~1"];
    let _rebased = checked(git(dir, &[&COMMITTER[..], &rebase].concat()))?;
    let _pushed = checked(git(
        dir,
        &[
            "push",
            "--quiet",
            "origin",
            &format!("HEAD:refs/heads/{branch}"),
        ],
    ))?;
    Ok(true)
}

fn pins_query(refs: &[String]) -> String {
    let fields: Vec<String> = refs
        .iter()
        .enumerate()
        .map(|(index, reference)| {
            format!("pins{index}: object(expression: \"{reference}:{PINS}\") {{ ... on Blob {{ text }} }}")
        })
        .collect();
    format!(
        "query($owner: String!, $name: String!) {{ repository(owner: $owner, name: $name) {{ {} }} }}",
        fields.join(" ")
    )
}

fn pin_texts(repository: &str) -> Result<Vec<String>, String> {
    let value: Value = serde_json::from_str(repository).map_err(|err| err.to_string())?;
    let fields = value
        .as_object()
        .ok_or_else(|| format!("the pins lookup answered {repository}"))?;
    fields
        .iter()
        .filter(|(_, blob)| !blob.is_null())
        .map(|(field, blob)| {
            blob.get("text")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("{field} of the pins lookup has no text: {blob}"))
        })
        .collect()
}

struct GhCli {
    repo: String,
}

impl GhCli {
    fn gh(&self, args: &[&str]) -> Command {
        let mut command = Command::new("gh");
        let _configured: &mut Command = command.args(args).args(["--repo", &self.repo]);
        command
    }

    fn api(&self, path: &str, args: &[&str]) -> Result<String, String> {
        let mut command = Command::new("gh");
        let _configured: &mut Command = command
            .args(["api", &format!("repos/{}/{path}", self.repo)])
            .args(args);
        checked(command)
    }
}

impl GitHub for GhCli {
    fn releases(&mut self) -> Result<Releases, String> {
        let lines = self.api(
            "releases",
            &[
                "--paginate",
                "--jq",
                ".[] | {tag: .tag_name, draft: .draft, body: (.body // \"\"), assets: [.assets[] | select(.state == \"uploaded\") | .name]}",
            ],
        )?;
        lines
            .lines()
            .map(|line| {
                let value: Value = serde_json::from_str(line).map_err(|err| err.to_string())?;
                let text = |field: &str| {
                    value
                        .get(field)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                };
                let assets = value
                    .get("assets")
                    .and_then(Value::as_array)
                    .map(|names| {
                        names
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let draft = value
                    .get("draft")
                    .and_then(Value::as_bool)
                    .unwrap_or_default();
                Ok((
                    text("tag"),
                    Release {
                        assets,
                        body: text("body"),
                        draft,
                    },
                ))
            })
            .collect()
    }

    fn create(&mut self, tag: &str, notes: &str, files: &[PathBuf]) -> Result<(), String> {
        let mut command = self.gh(&[
            "release",
            "create",
            tag,
            "--draft",
            "--latest=false",
            "--title",
            tag,
            "--notes",
            notes,
        ]);
        let _files: &mut Command = command.args(files);
        checked(command).map(drop)
    }

    fn upload(&mut self, tag: &str, files: &[PathBuf]) -> Result<(), String> {
        let mut command = self.gh(&["release", "upload", tag, "--clobber"]);
        let _files: &mut Command = command.args(files);
        checked(command).map(drop)
    }

    fn publish(&mut self, tag: &str, target: &str) -> Result<(), String> {
        checked(self.gh(&[
            "release",
            "edit",
            tag,
            "--draft=false",
            "--latest=false",
            "--target",
            target,
        ]))
        .map(drop)
    }

    fn download(&mut self, tag: &str, names: &[String], dir: &Path) -> Result<(), String> {
        let mut command = self.gh(&["release", "download", tag, "--clobber", "--dir"]);
        let _dir: &mut Command = command.arg(dir);
        for name in names {
            let _pattern: &mut Command = command.args(["--pattern", name]);
        }
        checked(command).map(drop)
    }

    fn delete(&mut self, tag: &str) -> Result<(), String> {
        checked(self.gh(&["release", "delete", tag, "--yes"])).map(drop)
    }

    fn open_pins(&mut self) -> Result<Vec<String>, String> {
        let pulls = checked(self.gh(&[
            "pr",
            "list",
            "--state",
            "open",
            "--limit",
            "1000",
            "--json",
            "number",
            "--jq",
            ".[].number",
        ]))?;
        let refs: Vec<String> = iter::once("HEAD".to_owned())
            .chain(pulls.lines().map(|pull| format!("refs/pull/{pull}/head")))
            .collect();
        let (owner, name) = self
            .repo
            .split_once('/')
            .ok_or_else(|| format!("--repo {} is not OWNER/NAME", self.repo))?;
        let mut command = Command::new("gh");
        let _configured: &mut Command = command.args([
            "api",
            "graphql",
            "-f",
            &format!("query={}", pins_query(&refs)),
            "-f",
            &format!("owner={owner}"),
            "-f",
            &format!("name={name}"),
            "--jq",
            ".data.repository",
        ]);
        pin_texts(&checked(command)?)
    }
}

fn options(args: &[String]) -> Result<BTreeMap<&str, &str>, String> {
    let mut options = BTreeMap::new();
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let name = flag.strip_prefix("--").ok_or_else(|| USAGE.to_owned())?;
        let value = rest.next().ok_or_else(|| USAGE.to_owned())?;
        let _previous = options.insert(name, value.as_str());
    }
    Ok(options)
}

fn required<'a>(options: &BTreeMap<&str, &'a str>, name: &str) -> Result<&'a str, String> {
    options
        .get(name)
        .copied()
        .ok_or_else(|| format!("missing --{name}\n{USAGE}"))
}

fn read_pins() -> Result<PinFile, String> {
    parse_pins(&fs::read_to_string(PINS).map_err(|err| format!("{PINS}: {err}"))?)
}

fn run(args: &[String]) -> Result<String, String> {
    let (command, rest) = args.split_first().ok_or_else(|| USAGE.to_owned())?;
    let options = options(rest)?;
    let github = || {
        required(&options, "repo").map(|repo| GhCli {
            repo: repo.to_owned(),
        })
    };
    let registry = parse_registry(REGISTRY)?;
    match command.as_str() {
        "upload" => {
            let built = built(&registry, Path::new(required(&options, "assets")?))?;
            let notes = built_for(required(&options, "built-for")?);
            let mut pins = read_pins()?;
            let mut gh = github()?;
            upload(&mut gh, &built, &notes)?;
            pins.tools = built.pins;
            fs::write(PINS, render_pins(&pins)).map_err(|err| format!("{PINS}: {err}"))?;
            let pushed = match options.get("push") {
                Some(branch) => push(Path::new("."), branch)?,
                None => false,
            };
            let published = match options.get("publish") {
                Some(target) => publish(&mut gh, &pins.tools, target)?,
                None => Vec::new(),
            };
            Ok(format!(
                "pinned {} tools; pushed new pins: {pushed}; published: {}",
                pins.tools.len(),
                published.join(" ")
            ))
        }
        "publish" => {
            let published = publish(
                &mut github()?,
                &read_pins()?.tools,
                required(&options, "target")?,
            )?;
            Ok(format!("published: {}", published.join(" ")))
        }
        "distdir" => {
            let dir = PathBuf::from(required(&options, "dir")?);
            fs::create_dir_all(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
            let downloaded = distdir(&mut github()?, &registry, &read_pins()?.tools, &dir)?;
            let rc = required(&options, "rc")?;
            let line = format!("common --distdir={}\n", dir.display()).replace('\\', "/");
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(rc)
                .and_then(|mut file| file.write_all(line.as_bytes()))
                .map_err(|err| format!("{rc}: {err}"))?;
            Ok(format!("downloaded the drafts: {}", downloaded.join(" ")))
        }
        "prune" => {
            let notes = built_for(required(&options, "built-for")?);
            Ok(format!(
                "deleted: {}",
                prune(&mut github()?, &notes)?.join(" ")
            ))
        }
        "verify" => {
            let built = built(&registry, Path::new(required(&options, "assets")?))?;
            let manifest = required(&options, "manifest")?;
            let subjects = verify(&registry, &built, &read_pins()?.tools)?;
            fs::write(manifest, subjects).map_err(|err| format!("{manifest}: {err}"))?;
            Ok(format!(
                "the rebuild matches every pin of {PINS}; wrote {manifest}"
            ))
        }
        _ => Err(USAGE.to_owned()),
    }
}

fn main() -> ExitCode {
    if let Some(dir) = env::var_os("BUILD_WORKSPACE_DIRECTORY")
        && let Err(err) = env::set_current_dir(&dir)
    {
        drop(writeln!(io::stderr(), "release: {}: {err}", dir.display()));
        return ExitCode::FAILURE;
    }
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(message) => {
            drop(writeln!(io::stdout(), "release: {message}"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "release: {error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[path = "release_tests.rs"]
mod tests;
