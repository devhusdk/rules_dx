use super::recording::{case_config, text_of};
use super::{Case, RUNFILES_DIR, RUNFILES_MANIFEST_FILE};
use crate::real::PathTool;
use crate::real::RealTool;
use crate::real::real_fixtures::bound_tool;
use crate::real::real_fixtures::plain_tool;
use crate::real::tool_env;
use quality_exec::schema::Runfiles;
use std::path::Path;
use std::path::PathBuf;

fn helper_tool(root: &Path, name: &str) -> PathTool {
    let dir = root.join("path-tools").join(name);
    std::fs::create_dir_all(&dir).expect("path tool dir");
    let binary = dir.join(name);
    if tool_env::runfiles(name) == Runfiles::Own {
        std::fs::create_dir_all(dir.join(format!("{name}.runfiles"))).expect("runfiles tree");
    } else {
        std::fs::write(dir.join(format!("{name}.runfiles_manifest")), "").expect("manifest");
    }
    PathTool {
        args: vec!["lead".to_owned()],
        binary,
        name: name.to_owned(),
    }
}

fn fsharplint_files() -> Vec<(String, Vec<u8>)> {
    vec![
        (
            "dx-fsharplint/context.json".to_owned(),
            br#"{"defines":["DEBUG"],"langversion":"8.0","refs":["dx-fsharplint/ref/0-lib.dll"],"sources":["a/a.fs"]}"#.to_vec(),
        ),
        ("dx-fsharplint/ref/0-lib.dll".to_owned(), Vec::new()),
    ]
}

fn with_nested_sqlfluff(mut files: Vec<(String, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    files.push((
        "db/.sqlfluff".to_owned(),
        b"[sqlfluff]\nmax_line_length = 80\n".to_vec(),
    ));
    files
}

fn scalafix_jars() -> Vec<(String, Vec<u8>)> {
    let mut writer = dx_archive_testing::RawZip::new();
    writer
        .add_file("META-INF/semanticdb/a/A.scala.semanticdb", b"db")
        .expect("semanticdb member");
    let jar = writer.finish().expect("jar");
    vec![
        ("dx-scalafix/aux/0-lib.jar".to_owned(), jar.clone()),
        ("dx-scalafix/owned/a.jar".to_owned(), jar),
    ]
}

pub(super) fn case_tool(case: &Case, root: &Path) -> (RealTool, Option<PathBuf>) {
    let configured = RealTool {
        edition: case.edition.map(str::to_owned),
        ..case
            .config
            .map_or_else(plain_tool, |rel| bound_tool(rel, case_config(case.tool_id)))
    };
    let args = match case.tool_id {
        "trivy_image_config" | "container_structure_test" => {
            use std::fs;
            let layout = root.join("image-layout");
            fs::create_dir_all(layout.join("blobs").join("sha256")).expect("layout dir");
            let blob = |name: &str, text: String| {
                fs::write(layout.join("blobs").join("sha256").join(name), text).expect("blob");
            };
            let (config, manifest) = ("aa".repeat(32), "bb".repeat(32));
            blob(&config, "{}".to_owned());
            blob(
                &manifest,
                format!(r#"{{"config":{{"digest":"sha256:{config}"}},"layers":[]}}"#),
            );
            fs::write(
                layout.join("index.json"),
                format!(r#"{{"manifests":[{{"digest":"sha256:{manifest}"}}]}}"#),
            )
            .expect("layout index");
            let test = root.join("structure.yaml");
            fs::write(&test, "schemaVersion: 2.0.0\n").expect("structure test");
            let mut args = vec![text_of(layout.as_os_str())];
            if case.tool_id == "container_structure_test" {
                args.push(text_of(test.as_os_str()));
            }
            args
        }
        _ => configured.args,
    };
    let configured = RealTool {
        args,
        tool_files: match case.tool_id {
            "dialyzer" => vec![
                ("dx-dialyzer/aux/0/b.beam".to_owned(), Vec::new()),
                ("dx-dialyzer/owned/a.beam".to_owned(), Vec::new()),
                ("dx-dialyzer/pa/c.beam".to_owned(), Vec::new()),
                ("dx-dialyzer/plt/000-core.plt".to_owned(), Vec::new()),
            ],
            "fsharplint" => fsharplint_files(),
            "weeder" => vec![("weeder.hie/A.hie".to_owned(), Vec::new())],
            "zanuda" => vec![("dx-zanuda/impl/lib/a.ml.cmt".to_owned(), Vec::new())],
            "spotbugs" => vec![("dx-spotbugs/owned/a.jar".to_owned(), Vec::new())],
            "scalafix" => scalafix_jars(),
            "sqlfluff" => with_nested_sqlfluff(configured.tool_files),
            _ => configured.tool_files,
        },
        ..configured
    };
    let (binary, runfiles) = match case.key {
        RUNFILES_DIR => {
            let binary = root.join(case.tool_id).join(case.tool_id);
            let tree = root
                .join(case.tool_id)
                .join(format!("{}.runfiles", case.tool_id));
            std::fs::create_dir_all(&tree).expect("runfiles tree");
            (binary, Some(tree))
        }
        RUNFILES_MANIFEST_FILE => {
            let binary = root.join(case.tool_id).join(case.tool_id);
            let manifest = root
                .join(case.tool_id)
                .join(format!("{}.runfiles_manifest", case.tool_id));
            std::fs::create_dir_all(root.join(case.tool_id)).expect("tool dir");
            std::fs::write(&manifest, "").expect("runfiles manifest");
            (binary, Some(manifest))
        }
        _ if case.tool_id == "chktex" => (
            PathBuf::from("external/texlive/bin/x86_64-linux/chktex"),
            None,
        ),
        _ => (
            PathBuf::from(format!("external/{0}/{0}", case.tool_id)),
            None,
        ),
    };
    let path_tools = case
        .path_tools
        .iter()
        .map(|&name| helper_tool(root, name))
        .collect();
    (
        RealTool {
            binary,
            path_tools,
            ..configured
        },
        runfiles,
    )
}
