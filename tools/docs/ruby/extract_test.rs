use core::fmt::Write as _;
use dx_testing::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use documentation_ir::proto::{DocIr, Symbol, SymbolKind};
use documentation_ir::{decode_shard, validate_shard};
use shard_test_support::{extension, find, line_of, shard};
use std::fs;

const PREFIX: &str = "ruby:geometry:";
const GEOMETRY: &str = "tools/docs/ruby/fixture/lib/geometry.rb";
const SHAPES: &str = "tools/docs/ruby/fixture/lib/geometry/shapes.rb";
const CRLF_SHAPES: &str = "tools/docs/ruby/fixture/crlf/shapes.rb";

#[derive(Clone, Copy)]
struct RunArgs<'paths> {
    yard_lib: &'paths Path,
    own: &'paths Path,
    srcs: &'paths Path,
    deps: &'paths Path,
    cwd: &'paths Path,
    home: &'paths Path,
    plugin_lib: Option<&'paths Path>,
}

struct Driver {
    _scratch: dx_test_scratch::TempDir,
    dir: PathBuf,
    root: PathBuf,
}

impl Driver {
    fn manifest(&self, name: &str, files: &[&str]) -> Result<PathBuf, String> {
        let path = self.dir.join(name);
        let text = files.iter().fold(String::new(), |mut out, rel| {
            writeln!(out, "{}\t{rel}\t0", self.root.join(rel).display()).unwrap_or_default();
            out
        });
        fs::write(&path, text).map_err(|error| format!("write the manifest: {error}"))?;
        Ok(path)
    }

    fn new(name: &str) -> Result<Self, String> {
        let dir_tmp = dx_test_scratch::scratch(name)?;
        let dir = dir_tmp.path().to_path_buf();
        let broken = dx_testing::env_file("DX_TESTDATA_BROKEN");
        let root = broken
            .ancestors()
            .nth(6)
            .ok_or("the runfiles root")?
            .to_path_buf();
        Ok(Self {
            _scratch: dir_tmp,
            dir,
            root,
        })
    }

    fn out(&self) -> PathBuf {
        self.dir.join("out.json")
    }

    fn run(
        &self,
        yard_lib: &Path,
        own: &Path,
        cwd: &Path,
        home: &Path,
        plugin_lib: Option<&Path>,
    ) -> Result<(i32, String), String> {
        let srcs = self.manifest("context.tsv", &[])?;
        let deps = self.dir.join("deps.tsv");
        fs::write(&deps, "").map_err(|error| format!("write the deps manifest: {error}"))?;
        self.run_with(RunArgs {
            yard_lib,
            own,
            srcs: &srcs,
            deps: &deps,
            cwd,
            home,
            plugin_lib,
        })
    }

    fn run_with(&self, args: RunArgs<'_>) -> Result<(i32, String), String> {
        let RunArgs {
            yard_lib,
            own,
            srcs,
            deps,
            cwd,
            home,
            plugin_lib,
        } = args;
        let mut command = Command::new(dx_testing::env_file("DX_RUBY"));
        let _unused = command.arg("--disable-gems").arg("-I").arg(yard_lib);
        if let Some(lib) = plugin_lib {
            let _unused2 = command.arg("-I").arg(lib);
        }
        let output = command
            .arg(dx_testing::env_file("DX_YARD_DUMP"))
            .arg("--own")
            .arg(own)
            .arg("--srcs")
            .arg(srcs)
            .arg("--deps")
            .arg(deps)
            .arg("--scratch")
            .arg(self.dir.join("home"))
            .arg("--out")
            .arg(self.dir.join("out.json"))
            .current_dir(cwd)
            .env_clear()
            .envs(dx_testing::hermetic_vars(home))
            .env("PATH", self.dir.join("bin"))
            .run_output()
            .map_err(|error| format!("run ruby: {error}"))?;
        Ok((
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }
}

fn symbol<'a>(shard: &'a DocIr, name: &str) -> Result<&'a Symbol, String> {
    shard_test_support::symbol(shard, &format!("{PREFIX}{name}"))
}

#[test]
fn the_fixture_shard_maps_every_shape() {
    let shard = shard("DX_FIXTURE_SHARD").unwrap();
    validate_shard(&shard).expect("validate_shard passes");
    assert_eq!(shard.language, "ruby");
    assert_eq!(shard.package, "geometry");
    for (qualified, kind, display) in [
        ("Geometry", SymbolKind::Module, "Geometry"),
        (
            "Geometry.DIMENSIONS",
            SymbolKind::Constant,
            "Geometry::DIMENSIONS",
        ),
        ("Geometry.Sized", SymbolKind::Module, "Geometry::Sized"),
        (
            "Geometry.Sized.zero~3F",
            SymbolKind::Method,
            "Geometry::Sized#zero?",
        ),
        ("Geometry.Shape", SymbolKind::Class, "Geometry::Shape"),
        (
            "Geometry.Shape.scale",
            SymbolKind::Method,
            "Geometry::Shape#scale",
        ),
        ("Geometry.Circle", SymbolKind::Class, "Geometry::Circle"),
        (
            "Geometry.Circle.area",
            SymbolKind::Method,
            "Geometry::Circle#area",
        ),
        (
            "Geometry.Circle.self.unit",
            SymbolKind::Method,
            "Geometry::Circle.unit",
        ),
        (
            "Geometry.Circle.empty~3F",
            SymbolKind::Method,
            "Geometry::Circle#empty?",
        ),
        (
            "Geometry.Circle.~3C~3D~3E",
            SymbolKind::Method,
            "Geometry::Circle#<=>",
        ),
        (
            "Geometry.Circle.radius",
            SymbolKind::Property,
            "Geometry::Circle#radius",
        ),
        (
            "Geometry.Circle.label",
            SymbolKind::Property,
            "Geometry::Circle#label",
        ),
        (
            "Geometry.Circle.initialize",
            SymbolKind::Method,
            "Geometry::Circle#initialize",
        ),
        (
            "Geometry.Circle.diameter",
            SymbolKind::Method,
            "Geometry::Circle#diameter",
        ),
        (
            "Geometry.Circle.shift",
            SymbolKind::Method,
            "Geometry::Circle#shift",
        ),
    ] {
        let found = symbol(&shard, qualified).expect("symbol");
        assert_eq!(found.kind(), kind, "{qualified}");
        assert_eq!(found.display_name, display, "{qualified}");
    }
    let ids: Vec<&str> = shard.symbols.iter().map(|item| item.id.as_str()).collect();
    for hidden in ["cache_key", "recompute", "label~3D"] {
        assert!(
            !ids.iter().any(|id| id.ends_with(hidden)),
            "{hidden} leaked: {ids:?}"
        );
    }
}

#[test]
fn signatures_docs_types_and_sources_come_from_yard() {
    let shard = shard("DX_FIXTURE_SHARD").unwrap();
    let shape = symbol(&shard, "Geometry.Shape").expect("symbol");
    assert_eq!(shape.signature_text, "class Geometry::Shape");
    assert_eq!(shape.doc_markdown, "A closed plane figure.");
    let scale = symbol(&shard, "Geometry.Shape.scale").expect("symbol");
    assert_eq!(scale.signature_text, "def scale(factor)");
    assert_eq!(scale.doc_markdown, "Scales the shape by a factor.");
    assert_eq!(scale.params.len(), 1);
    assert_eq!(
        (
            scale.params[0].name.as_str(),
            scale.params[0].r#type.as_str(),
            scale.params[0].doc.as_str()
        ),
        (
            "factor",
            "Numeric",
            "the multiplier applied to every length."
        )
    );
    let returns = scale.returns.as_ref().expect("returns");
    assert_eq!(
        (returns.r#type.as_str(), returns.doc.as_str()),
        ("Shape", "a new, scaled shape.")
    );

    let area = symbol(&shard, "Geometry.Circle.area").expect("symbol");
    assert_eq!(area.signature_text, "def area");
    assert_eq!(area.doc_markdown, "Computes the area of the circle.");
    assert_eq!(area.params, []);
    assert_eq!(area.returns.as_ref().expect("returns").r#type, "Float");
    let source = area.source.as_ref().expect("a source");
    assert_eq!(
        (source.file.as_str(), source.line),
        (SHAPES, line_of("DX_FIXTURE_SHAPES_RB", "def area").unwrap())
    );
    assert!(!source.generated);
    assert_eq!(
        area.relations.as_ref().expect("relations").member_of,
        vec![format!("{PREFIX}Geometry.Circle")]
    );

    let circle = symbol(&shard, "Geometry.Circle").expect("symbol");
    assert_eq!(
        circle.signature_text,
        "class Geometry::Circle < Geometry::Shape"
    );
    assert_eq!(
        circle.relations.as_ref().expect("relations").implements,
        vec![format!("{PREFIX}Geometry.Sized")]
    );
    assert_eq!(
        symbol(&shard, "Geometry.Circle.self.unit")
            .expect("symbol")
            .signature_text,
        "def self.unit"
    );
    assert_eq!(
        symbol(&shard, "Geometry.Circle.radius")
            .expect("symbol")
            .signature_text,
        "attr_reader :radius"
    );
    assert_eq!(
        symbol(&shard, "Geometry.Circle.label")
            .expect("symbol")
            .signature_text,
        "attr_accessor :label"
    );
    assert_eq!(
        symbol(&shard, "Geometry.DIMENSIONS")
            .expect("symbol")
            .signature_text,
        "Geometry::DIMENSIONS = 2"
    );
    let module = symbol(&shard, "Geometry").expect("symbol");
    let module_source = module.source.as_ref().expect("a source");
    assert_eq!(
        (module_source.file.as_str(), module_source.line),
        (
            GEOMETRY,
            line_of("DX_FIXTURE_GEOMETRY_RB", "module Geometry").unwrap()
        )
    );
    for symbol in &shard.symbols {
        assert_eq!(
            extension(symbol, "ruby.config").unwrap(),
            Some("ruby=3.4.12;yard=0.9.45;format=1"),
            "{}",
            symbol.id
        );
    }
}

#[test]
fn undocumented_and_untyped_members_are_marked_incomplete() {
    let shard = shard("DX_FIXTURE_SHARD").unwrap();
    assert_eq!(
        extension(
            symbol(&shard, "Geometry.Circle.diameter").expect("symbol"),
            "ruby.incomplete"
        )
        .unwrap(),
        Some("doc;return_type")
    );
    assert_eq!(
        extension(
            symbol(&shard, "Geometry.Circle.shift").expect("symbol"),
            "ruby.incomplete"
        )
        .unwrap(),
        Some("param_types=offset")
    );
    assert_eq!(
        extension(
            symbol(&shard, "Geometry.Circle.area").expect("symbol"),
            "ruby.incomplete"
        )
        .unwrap(),
        None
    );
}

#[test]
fn a_dependent_library_links_into_its_dependency() {
    let ext = shard("DX_FIXTURE_EXT_SHARD").unwrap();
    validate_shard(&ext).expect("validate_shard passes");
    assert_eq!(ext.package, "geometry_ext");
    let square = find(&ext, "ruby:geometry_ext:GeometryExt.Square").expect("Square");
    assert_eq!(
        square.signature_text,
        "class GeometryExt::Square < Geometry::Shape"
    );
    assert_eq!(
        square.relations.as_ref().expect("relations").implements,
        vec![format!("{PREFIX}Geometry.Sized")]
    );
    let source = square.source.as_ref().expect("a source");
    assert_eq!(
        (source.file.as_str(), source.line),
        (
            "tools/docs/ruby/fixture/ext/square.rb",
            line_of("DX_FIXTURE_SQUARE_RB", "class Square").unwrap()
        )
    );
    assert!(
        find(&ext, "ruby:geometry_ext:Geometry").is_none(),
        "a reopened dependency namespace was documented again"
    );
    let helper = find(&ext, "ruby:geometry_ext:Geometry.self.unit_square").expect("unit_square");
    assert_eq!(
        helper.relations.as_ref().expect("relations").member_of,
        vec![format!("{PREFIX}Geometry")]
    );
    assert!(
        ext.symbols
            .iter()
            .all(|item| item.id.starts_with("ruby:geometry_ext:GeometryExt")
                || item.id == "ruby:geometry_ext:Geometry.self.unit_square"),
        "the dependency leaked into the shard"
    );
}

#[test]
fn a_changed_method_changes_only_that_symbol() {
    let base = shard("DX_FIXTURE_SHARD").unwrap();
    let changed = shard("DX_FIXTURE_CHANGED_SHARD").unwrap();
    assert_eq!(base.symbols.len(), changed.symbols.len());
    for (before, candidate) in base.symbols.iter().zip(&changed.symbols) {
        assert_eq!(before.id, candidate.id);
        let mut after = candidate.clone();
        if let Some(source) = after.source.as_mut() {
            source.file = source.file.replace("/changed/", "/lib/");
        }
        if before.id.ends_with("Geometry.Circle.area") {
            assert_ne!(before, &after);
            assert_eq!(after.signature_text, "def area(precision = 2)");
            assert_eq!(
                after.doc_markdown,
                "Computes the area of the circle, rounded to two decimals."
            );
        } else {
            assert_eq!(before, &after, "{}", before.id);
        }
    }
}

#[test]
fn crlf_sources_yield_the_same_shard() {
    let base = shard("DX_FIXTURE_SHARD").unwrap();
    let crlf = shard("DX_FIXTURE_CRLF_SHARD").unwrap();
    assert_eq!(base.symbols.len(), crlf.symbols.len());
    for (before, candidate) in base.symbols.iter().zip(&crlf.symbols) {
        let mut after = candidate.clone();
        if let Some(source) = after.source.as_mut()
            && source.file == CRLF_SHAPES
        {
            source.file = SHAPES.to_owned();
        }
        assert_eq!(before, &after, "{}", before.id);
    }
}

fn yard_lib() -> Result<PathBuf, String> {
    let lib = dx_testing::env_file("DX_YARD_RB");
    Ok(lib
        .parent()
        .ok_or("DX_YARD_RB has no parent")?
        .to_path_buf())
}

fn testdata() -> Result<PathBuf, String> {
    let broken = dx_testing::env_file("DX_TESTDATA_BROKEN");
    Ok(broken
        .parent()
        .ok_or("DX_TESTDATA_BROKEN has no parent")?
        .to_path_buf())
}

fn bytes_of(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("read {}: {error}", path.display()))
}

#[test]
fn a_namespace_a_dependency_opens_stays_with_the_dependency() {
    let driver = Driver::new("ruby-reopen").expect("driver");
    let dep = "tools/docs/ruby/fixture/testdata/reopen/dep.rb";
    let own = driver
        .manifest(
            "own.tsv",
            &["tools/docs/ruby/fixture/testdata/reopen/own.rb"],
        )
        .expect("manifest");
    let srcs = driver.manifest("context.tsv", &[dep]).expect("manifest");
    let deps = driver.dir.join("deps.tsv");
    fs::write(
        &deps,
        format!("bare\t{}\n", driver.root.join(dep).display()),
    )
    .expect("write the deps manifest");
    let (code, stderr) = driver
        .run_with(RunArgs {
            yard_lib: &yard_lib().expect("yard lib"),
            own: &own,
            srcs: &srcs,
            deps: &deps,
            cwd: &driver.dir,
            home: &driver.dir,
            plugin_lib: None,
        })
        .expect("run ruby");
    assert_eq!(code, 0i32, "{stderr}");
    let out = driver.dir.join("out.ir.pb");
    let (extract_code, extract_stderr) = extract(&driver.out(), &out).expect("run ruby_extract");
    assert_eq!(extract_code, 0i32, "{extract_stderr}");
    let shard = decode_shard(&bytes_of(&out).expect("read the shard")).expect("decode the shard");
    let ids: Vec<&str> = shard.symbols.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, ["ruby:geometry:Bare.self.extra"]);
    assert_eq!(
        shard.symbols[0]
            .relations
            .as_ref()
            .expect("relations")
            .member_of,
        ["ruby:bare:Bare"]
    );
}

#[test]
fn a_context_manifest_may_repeat_own_and_dep_files() {
    let driver = Driver::new("ruby-repeat").expect("driver");
    let dep = "tools/docs/ruby/fixture/testdata/reopen/dep.rb";
    let own_rel = "tools/docs/ruby/fixture/testdata/reopen/own.rb";
    let own = driver.manifest("own.tsv", &[own_rel]).expect("manifest");
    let deps = driver.dir.join("deps.tsv");
    fs::write(
        &deps,
        format!("bare\t{}\n", driver.root.join(dep).display()),
    )
    .expect("write the deps manifest");
    let mut outputs = Vec::new();
    for context in [&[dep][..], &[dep, own_rel, dep][..]] {
        let srcs = driver.manifest("context.tsv", context).expect("manifest");
        let (code, stderr) = driver
            .run_with(RunArgs {
                yard_lib: &yard_lib().expect("yard lib"),
                own: &own,
                srcs: &srcs,
                deps: &deps,
                cwd: &driver.dir,
                home: &driver.dir,
                plugin_lib: None,
            })
            .expect("run ruby");
        assert_eq!(code, 0i32, "{stderr}");
        outputs.push(bytes_of(&driver.out()).expect("read the output"));
    }
    assert_eq!(outputs[0], outputs[1]);
}

#[test]
fn the_driver_fails_on_a_syntax_error_and_writes_nothing() {
    let driver = Driver::new("ruby-broken").expect("driver");
    let rel = "tools/docs/ruby/fixture/testdata/broken.rb";
    let before = bytes_of(&driver.root.join(rel)).expect("read the source");
    let own = driver.manifest("own.tsv", &[rel]).expect("manifest");
    let (code, stderr) = driver
        .run(
            &yard_lib().expect("yard lib"),
            &own,
            &driver.dir,
            &driver.dir,
            None,
        )
        .expect("run ruby");
    assert_eq!(code, 1i32, "{stderr}");
    assert!(stderr.contains("Syntax error"), "{stderr}");
    assert!(!driver.out().exists());
    assert_eq!(
        bytes_of(&driver.root.join(rel)).expect("read the source"),
        before
    );
}

#[test]
fn the_driver_fails_on_a_missing_manifest_or_source() {
    let driver = Driver::new("ruby-missing").expect("driver");
    let missing = driver.dir.join("no-such.tsv");
    let (code, stderr) = driver
        .run(
            &yard_lib().expect("yard lib"),
            &missing,
            &driver.dir,
            &driver.dir,
            None,
        )
        .expect("run ruby");
    assert_eq!(code, 1i32, "{stderr}");
    assert!(stderr.contains("cannot read manifest"), "{stderr}");
    let own = driver
        .manifest("own.tsv", &["tools/docs/ruby/fixture/lib/nope.rb"])
        .expect("manifest");
    let (own_code, own_stderr) = driver
        .run(
            &yard_lib().expect("yard lib"),
            &own,
            &driver.dir,
            &driver.dir,
            None,
        )
        .expect("run ruby");
    assert_eq!(own_code, 1i32, "{own_stderr}");
    assert!(own_stderr.contains("does not exist"), "{own_stderr}");
    assert!(!driver.out().exists());
}

#[test]
fn the_driver_fails_without_yard() {
    let driver = Driver::new("ruby-noyard").expect("driver");
    let empty = driver.dir.join("empty-lib");
    fs::create_dir_all(&empty).expect("mkdir");
    let own = driver.manifest("own.tsv", &[SHAPES]).expect("manifest");
    let (code, stderr) = driver
        .run(&empty, &own, &driver.dir, &driver.dir, None)
        .expect("run ruby");
    assert_ne!(code, 0i32, "{stderr}");
    assert!(stderr.contains("yard"), "{stderr}");
    assert!(!driver.out().exists());
}

#[test]
fn a_private_only_library_fails_in_the_converter() {
    let driver = Driver::new("ruby-private").expect("driver");
    let own = driver
        .manifest(
            "own.tsv",
            &["tools/docs/ruby/fixture/testdata/private_only.rb"],
        )
        .expect("manifest");
    let (code, stderr) = driver
        .run(
            &yard_lib().expect("yard lib"),
            &own,
            &driver.dir,
            &driver.dir,
            None,
        )
        .expect("run ruby");
    assert_eq!(code, 0i32, "{stderr}");
    let shard = driver.dir.join("out.ir.pb");
    let (extract_code, extract_stderr) = extract(&driver.out(), &shard).expect("run ruby_extract");
    assert_eq!(extract_code, 1i32, "{extract_stderr}");
    assert!(
        extract_stderr.contains("no public Ruby API"),
        "{extract_stderr}"
    );
    assert!(!shard.exists());
}

#[test]
fn plugins_yardopts_and_home_config_are_never_loaded() {
    let driver = Driver::new("ruby-plugin").expect("driver");
    let plugin = testdata().expect("testdata").join("plugin");
    assert!(plugin.join(".yardopts").exists());
    assert!(plugin.join("home/.yard/config").exists());
    let own = driver
        .manifest("own.tsv", &[GEOMETRY, SHAPES])
        .expect("manifest");
    let sources =
        [GEOMETRY, SHAPES].map(|rel| bytes_of(&driver.root.join(rel)).expect("read the source"));
    let (code, stderr) = driver
        .run(
            &yard_lib().expect("yard lib"),
            &own,
            &plugin,
            &plugin.join("home"),
            Some(&plugin.join("lib")),
        )
        .expect("run ruby");
    assert_eq!(code, 0i32, "{stderr}");
    assert!(!stderr.contains("yard-evil"), "{stderr}");
    let mut written: Vec<String> = fs::read_dir(&driver.dir)
        .expect("list")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    written.sort();
    assert_eq!(
        written,
        ["context.tsv", "deps.tsv", "home", "out.json", "own.tsv"]
    );
    assert_eq!(
        [GEOMETRY, SHAPES].map(|rel| bytes_of(&driver.root.join(rel)).expect("read the source")),
        sources
    );
    let json = fs::read_to_string(driver.out()).expect("json");
    let fixture =
        fs::read_to_string(dx_testing::env_file("DX_FIXTURE_JSON")).expect("fixture json");
    assert_eq!(json, fixture);
}

fn extract(json: &Path, out: &Path) -> Result<(i32, String), String> {
    let output = Command::new(dx_testing::env_file("DX_RUBY_EXTRACT"))
        .arg("ruby_extract")
        .arg("--json")
        .arg(json)
        .arg("--package")
        .arg("geometry")
        .arg("--out")
        .arg(out)
        .run_output()
        .map_err(|error| format!("run ruby_extract: {error}"))?;
    Ok((
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

#[test]
fn the_converter_rejects_a_new_format_and_truncated_json() {
    let dir_tmp = dx_test_scratch::tempdir("ruby-extract");
    let dir = dir_tmp.path().to_path_buf();
    let json = fs::read_to_string(dx_testing::env_file("DX_FIXTURE_JSON")).expect("driver json");
    assert!(json.contains("\"format\": 1,"));
    let out = dir.join("shard.ir.pb");
    for (name, text, needle) in [
        (
            "new.json",
            json.replace("\"format\": 1,", "\"format\": 2,"),
            "format 2 is not supported",
        ),
        (
            "cut.json",
            json.get(..json.len() / 2)
                .expect("string slice within bounds")
                .to_owned(),
            "malformed",
        ),
    ] {
        fs::write(dir.join(name), text).expect("write");
        let (code, stderr) = extract(&dir.join(name), &out).expect("run ruby_extract");
        assert_eq!(code, 1i32, "{stderr}");
        assert!(stderr.contains(needle), "{stderr}");
        assert!(!out.exists());
    }
    fs::write(dir.join("ok.json"), &json).expect("write");
    let (code, stderr) = extract(&dir.join("ok.json"), &out).expect("run ruby_extract");
    assert_eq!(code, 0i32, "{stderr}");
    assert_eq!(
        fs::read(&out).expect("shard"),
        fs::read(dx_testing::env_file("DX_FIXTURE_SHARD")).expect("fixture")
    );
}

#[test]
fn another_subcommand_is_a_usage_error() {
    let output = Command::new(dx_testing::env_file("DX_RUBY_EXTRACT"))
        .arg("other")
        .run_output()
        .expect("run ruby_extract");
    dx_testing::assert_exit_code(&output, 2);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "ruby_extract: the first argument must be ruby_extract\n"
    );
}
