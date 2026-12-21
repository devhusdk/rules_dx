use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use dx_audit::license_policy::{LicensePolicy, load_licenses};
use dx_audit::locks::first_inventory_match;
use dx_audit::vuln::LockedPackage;

#[derive(Debug, Eq, PartialEq)]
enum Member {
    Bytes(Vec<u8>),
    File(PathBuf),
}

type Members = BTreeMap<String, Member>;

#[derive(Debug, Default)]
struct Bundle {
    members: Members,
    output: Option<(String, PathBuf)>,
}

#[derive(Debug)]
struct Manifest {
    head: PathBuf,
    member: String,
    output: PathBuf,
}

#[derive(Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Package {
    name: String,
    repo: String,
    set: String,
    version: String,
}

#[derive(Debug, Default)]
struct Plan {
    packages: BTreeSet<Package>,
    fetched: BTreeMap<String, PathBuf>,
    licenses: Bundle,
    manifest: Option<Manifest>,
    policy: Option<PathBuf>,
    sources: Bundle,
    unlicensed: BTreeSet<String>,
}

fn add(bundle: &mut Bundle, name: String, member: Member) -> Result<(), String> {
    if bundle.members.contains_key(&name) {
        return Err(format!("{name} is named twice"));
    }
    drop(bundle.members.insert(name, member));
    Ok(())
}

fn parse(list: &str) -> Result<Plan, String> {
    let mut plan = Plan::default();
    for line in list.lines() {
        let bad = || format!("bad line: {line}");
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["sources", root, path] => {
                plan.sources.output = Some(((*root).to_owned(), PathBuf::from(path)));
            }
            ["licenses", root, path] => {
                plan.licenses.output = Some(((*root).to_owned(), PathBuf::from(path)));
            }
            ["source", name, path] => add(
                &mut plan.sources,
                (*name).to_owned(),
                Member::File(PathBuf::from(path)),
            )?,
            ["text", name, path] => add(
                &mut plan.licenses,
                (*name).to_owned(),
                Member::File(PathBuf::from(path)),
            )?,
            ["manifest", member, head, output] => {
                plan.manifest = Some(Manifest {
                    head: PathBuf::from(head),
                    member: (*member).to_owned(),
                    output: PathBuf::from(output),
                });
            }
            ["unlicensed", repo] => {
                let _new = plan.unlicensed.insert((*repo).to_owned());
            }
            ["package", repo, set, name, version] => {
                let _new = plan.packages.insert(Package {
                    name: (*name).to_owned(),
                    repo: (*repo).to_owned(),
                    set: (*set).to_owned(),
                    version: (*version).to_owned(),
                });
            }
            ["policy", path] => plan.policy = Some(PathBuf::from(path)),
            ["fetched", path] => {
                let path = PathBuf::from(path);
                let sha256 = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .ok_or_else(bad)?
                    .to_owned();
                drop(plan.fetched.insert(sha256, path));
            }
            _ => return Err(bad()),
        }
    }
    Ok(plan)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|err| format!("{}: {err}", path.display()))
}

/// Adds the license.toml [[inventory]] texts of each unlicensed repo's package
/// to the licence bundle, and returns the repos still without a text.
fn license_packages(plan: &mut Plan, policy: &LicensePolicy) -> Result<BTreeSet<String>, String> {
    let mut licensed = BTreeSet::new();
    for Package {
        name,
        repo,
        set,
        version,
    } in &plan.packages
    {
        if !plan.unlicensed.contains(repo) {
            continue;
        }
        let package = LockedPackage {
            is_git: false,
            is_private: false,
            location: None,
            name: name.clone(),
            platform: None,
            set: set.clone(),
            version: version.clone(),
        };
        let Some(entry) = first_inventory_match(&package, &policy.inventory) else {
            continue;
        };
        if entry.texts.is_empty() {
            continue;
        }
        if !entry.copyright.is_empty() {
            add(
                &mut plan.licenses,
                format!("{repo}/COPYRIGHT"),
                Member::Bytes(format!("{}\n", entry.copyright.join("\n")).into_bytes()),
            )?;
        }
        for text in &entry.texts {
            let path = plan.fetched.get(&text.sha256).ok_or_else(|| {
                format!(
                    "{name}@{version}: license.toml text {} is not among the fetched texts",
                    text.url
                )
            })?;
            let got = dx_digest::sha256_hex(&read(path)?);
            if got != text.sha256 {
                return Err(format!(
                    "{name}@{version}: {} has sha256 {got}, license.toml pins {}",
                    text.url, text.sha256
                ));
            }
            add(
                &mut plan.licenses,
                format!("{repo}/{}", text.file_name()),
                Member::File(path.clone()),
            )?;
        }
        let _new = licensed.insert(repo.clone());
    }
    Ok(plan.unlicensed.difference(&licensed).cloned().collect())
}

/// Adds the file at path as entry, or, for a source directory such as a fetched
/// repo's `include`, each file under it in name order.
fn add_path(
    tar: &mut dx_archive::TarStream<Vec<u8>>,
    entry: &str,
    path: &Path,
) -> Result<(), String> {
    let failed = |err: io::Error| format!("{}: {err}", path.display());
    if fs::metadata(path).map_err(failed)?.is_dir() {
        let mut names = fs::read_dir(path)
            .map_err(failed)?
            .map(|child| child.map(|child| child.file_name()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(failed)?;
        names.sort();
        for name in names {
            add_path(
                tar,
                &format!("{entry}/{}", name.to_string_lossy()),
                &path.join(&name),
            )?;
        }
        return Ok(());
    }
    let mut file = fs::File::open(path).map_err(failed)?;
    let size = file.metadata().map_err(failed)?.len();
    tar.add_file_from(entry, size, &mut file, 0o644)
        .map_err(failed)
}

fn tar_gz(members: &Members, root: &str) -> Result<Vec<u8>, String> {
    let mut tar = dx_archive::TarStream::new(Vec::new());
    for (name, member) in members {
        let entry = format!("{root}/{name}");
        match member {
            Member::Bytes(bytes) => {
                let size = u64::try_from(bytes.len()).map_err(|err| format!("{entry}: {err}"))?;
                tar.add_file_from(&entry, size, &mut bytes.as_slice(), 0o644)
                    .map_err(|err| format!("{entry}: {err}"))?;
            }
            Member::File(path) => add_path(&mut tar, &entry, path)?,
        }
    }
    let image = tar.finish().map_err(|err| err.to_string())?;
    dx_archive::gzip(&image).map_err(|err| err.to_string())
}

fn write(bundle: &Bundle, what: &str) -> Result<(), String> {
    let (root, path) = bundle
        .output
        .as_ref()
        .ok_or_else(|| format!("the list names no {what} output"))?;
    fs::write(path, tar_gz(&bundle.members, root)?)
        .map_err(|err| format!("{}: {err}", path.display()))
}

/// Writes the SOURCE manifest, its head followed by one `unlicensed` line per
/// repo that ships no licence text, and adds it to the source bundle.
fn write_manifest(plan: &mut Plan) -> Result<(), String> {
    let path = plan.policy.clone().ok_or("the list names no policy")?;
    let toml = fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    let policy = load_licenses(Some(&toml)).map_err(|err| format!("{}: {err}", path.display()))?;
    let unlicensed = license_packages(plan, &policy)?;
    let manifest = plan.manifest.take().ok_or("the list names no manifest")?;
    let mut text = read(&manifest.head)?;
    for repo in &unlicensed {
        text.extend_from_slice(format!("unlicensed {repo}\n").as_bytes());
    }
    fs::write(&manifest.output, text)
        .map_err(|err| format!("{}: {err}", manifest.output.display()))?;
    add(
        &mut plan.sources,
        manifest.member,
        Member::File(manifest.output),
    )
}

fn run_plan(list: &str) -> Result<(), String> {
    let mut plan = parse(list)?;
    write_manifest(&mut plan)?;
    write(&plan.sources, "sources")?;
    write(&plan.licenses, "licenses")
}

fn run() -> Result<(), String> {
    let list = env::args_os().nth(1).ok_or("usage: bundle <list>")?;
    let text = fs::read_to_string(&list).map_err(|err| format!("{}: {err}", list.display()))?;
    run_plan(&text)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            drop(writeln!(io::stderr(), "bundle: {error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Members, parse, run_plan, tar_gz};
    use dx_test_scratch::{tempdir, write_file};
    use std::fs;
    use std::path::Path;

    fn members(bytes: &[u8]) -> Vec<(String, String)> {
        let mut found = Vec::new();
        dx_archive::visit_tar(
            dx_archive::gunzip(bytes, u64::MAX)
                .expect("gunzip")
                .as_slice(),
            dx_archive::Limits {
                max_entries: usize::MAX,
                max_entry_bytes: u64::MAX,
                max_total_bytes: u64::MAX,
            },
            |name, _kind, body| {
                let mut text = String::new();
                let _read = body.read_to_string(&mut text)?;
                found.push((name.to_owned(), text));
                Ok(())
            },
        )
        .expect("read tar");
        found
    }

    fn sources(root: &Path, list: &str) -> Members {
        parse(&list.replace("ROOT", &root.display().to_string()))
            .expect("parse")
            .sources
            .members
    }

    #[test]
    fn a_bundle_holds_each_member_under_its_root_in_name_order_whatever_the_list_order() {
        let root = tempdir("bundle-order");
        write_file(root.path(), "b.c", "b");
        write_file(root.path(), "a.c", "a");
        let forward = sources(
            root.path(),
            "source\tr/b.c\tROOT/b.c\nsource\tr/a.c\tROOT/a.c\n",
        );
        let backward = sources(
            root.path(),
            "source\tr/a.c\tROOT/a.c\nsource\tr/b.c\tROOT/b.c\n",
        );
        let bytes = tar_gz(&forward, "x-source").expect("bundle");
        assert_eq!(bytes, tar_gz(&backward, "x-source").expect("bundle"));
        assert_eq!(
            members(&bytes),
            [
                ("x-source/r/a.c".to_owned(), "a".to_owned()),
                ("x-source/r/b.c".to_owned(), "b".to_owned())
            ]
        );
    }

    #[test]
    fn a_source_directory_is_bundled_file_by_file_in_name_order() {
        let root = tempdir("bundle-directory");
        write_file(root.path(), "include/sys/b.h", "b");
        write_file(root.path(), "include/a.h", "a");
        write_file(root.path(), "include/sys/a.h", "c");
        let listed = sources(root.path(), "source\tr/include\tROOT/include\n");
        assert_eq!(
            members(&tar_gz(&listed, "x-source").expect("bundle")),
            [
                ("x-source/r/include/a.h".to_owned(), "a".to_owned()),
                ("x-source/r/include/sys/a.h".to_owned(), "c".to_owned()),
                ("x-source/r/include/sys/b.h".to_owned(), "b".to_owned())
            ]
        );
    }

    #[test]
    fn texts_go_to_the_licence_bundle_and_sources_to_the_source_bundle() {
        let plan = parse("sources\ts\tout/s.tar.gz\nlicenses\tl\tout/l.tar.gz\nsource\tr/a.c\ta.c\ntext\tr/LICENSE\tLICENSE\n")
            .expect("parse");
        assert_eq!(plan.sources.members.keys().collect::<Vec<_>>(), ["r/a.c"]);
        assert_eq!(
            plan.licenses.members.keys().collect::<Vec<_>>(),
            ["r/LICENSE"]
        );
        assert_eq!(
            plan.licenses.output.map(|(root, _)| root),
            Some("l".to_owned())
        );
    }

    const MIT: &str = "MIT License text";

    fn policy(sha256: &str, copyright: &str) -> String {
        format!(
            "[[inventory]]\npackage = \"beta-crate\"\nset = \"cargo\"\nlicense = \"MIT\"\nversions = \"=2.0.0\"\n{copyright}texts = [{{ url = \"https://example.com/beta/LICENSE-MIT\", sha256 = \"{sha256}\" }}]\n"
        )
    }

    struct Run {
        licenses: Vec<(String, String)>,
        manifest: String,
    }

    fn run_with(root: &Path, policy_text: &str, fetched: &str) -> Result<Run, String> {
        write_file(root, "license.toml", policy_text);
        write_file(root, "head", "recipe r\nrepo beta\nrepo gamma\n");
        write_file(root, "a.rs", "a");
        let fetched_path = root
            .join("texts")
            .join(dx_digest::sha256_hex(MIT.as_bytes()));
        write_file(
            root,
            &format!("texts/{}", dx_digest::sha256_hex(MIT.as_bytes())),
            fetched,
        );
        let r = root.display();
        run_plan(&format!(
            "sources\tx-source\t{r}/s.tar.gz\nlicenses\tx-licenses\t{r}/l.tar.gz\nmanifest\tx.SOURCE\t{r}/head\t{r}/x.SOURCE\nsource\tbeta/a.rs\t{r}/a.rs\nunlicensed\tbeta\nunlicensed\tgamma\npackage\tbeta\tcargo\tbeta-crate\t2.0.0\npackage\tgamma\tcabal\tgamma\t1.0.0\npolicy\t{r}/license.toml\nfetched\t{}\n",
            fetched_path.display()
        ))?;
        let sources = members(&fs::read(root.join("s.tar.gz")).expect("sources"));
        assert!(
            sources.iter().any(|(name, _)| name == "x-source/x.SOURCE"),
            "{sources:?}"
        );
        Ok(Run {
            licenses: members(&fs::read(root.join("l.tar.gz")).expect("licenses")),
            manifest: fs::read_to_string(root.join("x.SOURCE")).expect("manifest"),
        })
    }

    #[test]
    fn an_inventory_text_licenses_its_package_repo_and_the_manifest_lists_only_repos_still_without_one()
     {
        let root = tempdir("bundle-inventory");
        let run = run_with(
            root.path(),
            &policy(
                &dx_digest::sha256_hex(MIT.as_bytes()),
                "copyright = [\"Copyright Beta\"]\n",
            ),
            MIT,
        )
        .expect("run");
        assert_eq!(
            run.licenses,
            [
                (
                    "x-licenses/beta/COPYRIGHT".to_owned(),
                    "Copyright Beta\n".to_owned()
                ),
                ("x-licenses/beta/LICENSE-MIT".to_owned(), MIT.to_owned())
            ]
        );
        assert_eq!(
            run.manifest,
            "recipe r\nrepo beta\nrepo gamma\nunlicensed gamma\n"
        );
    }

    #[test]
    fn a_fetched_text_whose_bytes_differ_from_the_pinned_sha256_is_an_error() {
        let root = tempdir("bundle-digest");
        let error = run_with(
            root.path(),
            &policy(&dx_digest::sha256_hex(MIT.as_bytes()), ""),
            "tampered",
        )
        .err()
        .expect("digest mismatch");
        assert!(
            error.starts_with("beta-crate@2.0.0: https://example.com/beta/LICENSE-MIT has sha256"),
            "{error}"
        );
    }

    #[test]
    fn an_inventory_text_missing_from_the_fetched_texts_is_an_error() {
        let root = tempdir("bundle-unfetched");
        let error = run_with(
            root.path(),
            &policy(&dx_digest::sha256_hex(b"other"), ""),
            MIT,
        )
        .err()
        .expect("missing text");
        assert_eq!(
            error,
            "beta-crate@2.0.0: license.toml text https://example.com/beta/LICENSE-MIT is not among the fetched texts"
        );
    }

    #[test]
    fn a_line_of_unknown_kind_or_shape_is_an_error() {
        assert_eq!(
            parse("frobnicate\tx\ty").map(|_| ()),
            Err("bad line: frobnicate\tx\ty".to_owned())
        );
        assert_eq!(
            parse("source\tx").map(|_| ()),
            Err("bad line: source\tx".to_owned())
        );
    }

    #[test]
    fn a_missing_member_file_is_an_error_naming_it() {
        let root = tempdir("bundle-missing");
        let missing = sources(root.path(), "source\tr/gone.c\tROOT/gone.c\n");
        let error = tar_gz(&missing, "x").expect_err("missing file");
        let listed = format!("{}/gone.c", root.path().display());
        assert_eq!(
            error,
            format!("{listed}: {}", fs::File::open(&listed).expect_err("gone"))
        );
    }
}
