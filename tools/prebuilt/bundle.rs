use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

type Members = BTreeMap<String, PathBuf>;

#[derive(Debug, Default)]
struct Bundle {
    members: Members,
    output: Option<(String, PathBuf)>,
}

#[derive(Debug, Default)]
struct Plan {
    licenses: Bundle,
    sources: Bundle,
}

fn parse(list: &str) -> Result<Plan, String> {
    let mut plan = Plan::default();
    for line in list.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (bundle, output) = match fields.first().copied() {
            Some("sources") => (&mut plan.sources, true),
            Some("licenses") => (&mut plan.licenses, true),
            Some("source") => (&mut plan.sources, false),
            Some("text") => (&mut plan.licenses, false),
            _ => return Err(format!("bad line: {line}")),
        };
        let [_, name, path] = fields.as_slice() else {
            return Err(format!("bad line: {line}"));
        };
        if output {
            bundle.output = Some(((*name).to_owned(), PathBuf::from(path)));
        } else {
            drop(
                bundle
                    .members
                    .insert((*name).to_owned(), PathBuf::from(path)),
            );
        }
    }
    Ok(plan)
}

fn tar_gz(members: &Members, root: &str) -> Result<Vec<u8>, String> {
    let mut tar = dx_archive::TarStream::new(Vec::new());
    for (member, path) in members {
        let failed = |err: io::Error| format!("{}: {err}", path.display());
        let mut file = fs::File::open(path).map_err(failed)?;
        let size = file.metadata().map_err(failed)?.len();
        tar.add_file_from(&format!("{root}/{member}"), size, &mut file, 0o644)
            .map_err(failed)?;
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

fn run() -> Result<(), String> {
    let list = env::args_os().nth(1).ok_or("usage: bundle <list>")?;
    let text = fs::read_to_string(&list).map_err(|err| format!("{}: {err}", list.display()))?;
    let plan = parse(&text)?;
    write(&plan.sources, "sources")?;
    write(&plan.licenses, "licenses")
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
    use super::{Members, parse, tar_gz};
    use dx_test_scratch::{tempdir, write_file};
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
        assert!(
            error.starts_with(&format!("{}", root.path().join("gone.c").display())),
            "{error}"
        );
    }
}
