//! The crate.
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use documentation_ir::proto::SymbolKind;
    use documentation_ir::validate_shard;
    use shard_test_support::{ids, line_of, shard, symbol};

    const SHAPES: &str = "scala:shapes:dx.fixture.shapes.";

    struct Driver {
        _scratch: dx_test_scratch::TempDir,
        dir: PathBuf,
    }

    impl Driver {
        fn classpath(&self, jars: &[&str]) -> PathBuf {
            let path = self.dir.join("classpath.txt");
            let text = jars
                .iter()
                .map(|jar| format!("{jar}\n"))
                .collect::<Vec<_>>()
                .concat();
            fs::write(&path, text).expect("write the classpath");
            path
        }

        fn manifest(&self, files: &[PathBuf]) -> PathBuf {
            let path = self.dir.join("srcs.tsv");
            let text = files
                .iter()
                .map(|file| format!("{}\t{}\t0\n", file.display(), file.display()))
                .collect::<Vec<_>>()
                .concat();
            fs::write(&path, text).expect("write the manifest");
            path
        }

        fn new(name: &str) -> Self {
            let scratch = dx_test_scratch::scratch(name).unwrap();
            let dir = scratch.path().to_path_buf();
            Self {
                _scratch: scratch,
                dir,
            }
        }

        fn out(&self) -> PathBuf {
            self.dir.join("out.api.json")
        }

        fn run(&self, manifest: &Path, classpath: &Path) -> (i32, String) {
            self.run_owning(manifest, classpath, &[])
        }

        fn run_owning(
            &self,
            manifest: &Path,
            classpath: &Path,
            own_jars: &[&str],
        ) -> (i32, String) {
            self.run_tool("DX_SCALADOC_EXTRACT", manifest, classpath, own_jars)
        }

        fn run_tool(
            &self,
            tool: &str,
            manifest: &Path,
            classpath: &Path,
            own_jars: &[&str],
        ) -> (i32, String) {
            let own_jars_file = self.dir.join("own_jars.txt");
            let text = own_jars
                .iter()
                .map(|jar| format!("{jar}\n"))
                .collect::<Vec<_>>()
                .concat();
            fs::write(&own_jars_file, text).expect("write the own jars");
            let output = Command::new(dx_testing::env_file(tool))
                .arg("--srcs-manifest")
                .arg(manifest)
                .arg("--classpath-file")
                .arg(classpath)
                .arg("--own-jars-file")
                .arg(&own_jars_file)
                .arg("--release")
                .arg("11")
                .arg("--out")
                .arg(self.out())
                .output()
                .expect("run scaladoc_extract");
            (
                output.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            )
        }

        fn run_with(&self, tool: &str, manifest: &Path, classpath: &Path) -> (i32, String) {
            self.run_tool(tool, manifest, classpath, &[])
        }

        fn source(&self, name: &str, text: &str) -> PathBuf {
            dx_test_scratch::write(&self.dir, name, text).unwrap();
            self.dir.join(name)
        }
    }

    #[test]
    fn the_shapes_shard_maps_every_public_symbol() {
        let shard = shard("DX_SHAPES_SHARD").unwrap();
        validate_shard(&shard).expect("validate_shard passes");
        assert_eq!(shard.language, "scala");
        assert_eq!(shard.package, "shapes");
        let expected = vec![
            ("Circle", SymbolKind::Class),
            ("Circle.Circle~28Double~29", SymbolKind::Method),
            ("Circle.Size", SymbolKind::TypeAlias),
            ("Circle.area~28~29", SymbolKind::Function),
            ("Circle.radius", SymbolKind::Property),
            ("Circle.scale~28Double~29", SymbolKind::Function),
            ("Circle.scale~28Double~2CDouble~29", SymbolKind::Function),
            ("Point", SymbolKind::Class),
            ("Point.Point~28Double~2CDouble~29", SymbolKind::Method),
            ("Point.x", SymbolKind::Property),
            ("Point.y", SymbolKind::Property),
            ("Point~24", SymbolKind::Class),
            ("Point~24.origin~28~29", SymbolKind::Function),
            ("Scalable", SymbolKind::Interface),
            ("Scalable.scale~28Double~29", SymbolKind::Function),
            ("Shape", SymbolKind::Interface),
            ("Shape.area~28~29", SymbolKind::Function),
            ("Stretchable", SymbolKind::Interface),
            (
                "Stretchable.scale~28Double~2CDouble~29",
                SymbolKind::Function,
            ),
        ];
        for entry in &expected {
            let (suffix, kind) = (&entry.0, &entry.1);
            let id = format!("{SHAPES}{suffix}");
            assert_eq!(symbol(&shard, &id).unwrap().kind, i32::from(*kind), "{id}");
        }
        let mut actual = ids(&shard);
        actual.sort_unstable();
        let mut wanted: Vec<String> = expected
            .into_iter()
            .map(|(suffix, _)| format!("{SHAPES}{suffix}"))
            .collect();
        wanted.sort_unstable();
        assert_eq!(
            actual, wanted,
            "private, inherited and synthetic members leaked"
        );
    }

    #[test]
    fn a_function_carries_its_signature_docs_and_source() {
        let shard = shard("DX_SHAPES_SHARD").unwrap();
        let one = symbol(&shard, &format!("{SHAPES}Circle.scale~28Double~29")).unwrap();
        let two = symbol(
            &shard,
            &format!("{SHAPES}Circle.scale~28Double~2CDouble~29"),
        )
        .unwrap();
        assert_eq!(one.signature_text, "def scale(factor: Double): Circle");
        assert_eq!(one.doc_markdown, "Scales the radius by one factor.");
        assert_eq!(one.params.len(), 1);
        assert_eq!(one.params[0].doc, "the factor to multiply by");
        assert_eq!(
            two.signature_text,
            "def scale(horizontal: Double, vertical: Double): Circle"
        );
        assert!(
            two.doc_markdown.contains(
                "like [scale](dx:scala:shapes:dx.fixture.shapes.Circle.scale~28Double~29)."
            ),
            "{}",
            two.doc_markdown
        );
        assert_eq!(two.params.len(), 2);
        assert_eq!(two.params[1].name, "vertical");
        assert_eq!(two.params[1].r#type, "Double");
        assert_eq!(two.params[1].doc, "the second factor");
        assert_eq!(
            two.relations.as_ref().expect("relations").member_of,
            vec![format!("{SHAPES}Circle")]
        );
        assert_eq!(
            one.source.as_ref().expect("a source").line,
            line_of("DX_CIRCLE_SCALA", "def scale(factor: Double)").unwrap()
        );
        assert_eq!(
            two.source.as_ref().expect("a source").line,
            line_of("DX_CIRCLE_SCALA", "def scale(horizontal: Double").unwrap()
        );
        let circle = symbol(&shard, &format!("{SHAPES}Circle")).unwrap();
        assert_eq!(
            circle.source.as_ref().expect("a source").line,
            line_of("DX_CIRCLE_SCALA", "class Circle").unwrap()
        );
    }

    #[test]
    fn a_class_and_its_companion_get_distinct_ids() {
        let shard = shard("DX_SHAPES_SHARD").unwrap();
        let class = symbol(&shard, &format!("{SHAPES}Point")).unwrap();
        let object = symbol(&shard, &format!("{SHAPES}Point~24")).unwrap();
        assert_eq!(class.signature_text, "case class Point");
        assert_eq!(object.signature_text, "object Point");
        assert_eq!(
            object.source.as_ref().expect("a source").line,
            line_of("DX_CIRCLE_SCALA", "object Point").unwrap()
        );
        for synthetic in ["copy", "productArity", "canEqual", "apply", "unapply"] {
            assert!(
                shard
                    .symbols
                    .iter()
                    .all(|text_value| !text_value.id.contains(synthetic)),
                "{synthetic} leaked into {:?}",
                ids(&shard)
            );
        }
    }

    #[test]
    fn a_dependent_library_links_into_its_dependency() {
        let paint = shard("DX_PAINT_SHARD").unwrap();
        validate_shard(&paint).expect("validate_shard passes");
        let square = symbol(&paint, "scala:paint:dx.fixture.paint.Square").unwrap();
        assert_eq!(
            square.relations.as_ref().expect("relations").implements,
            vec![format!("{SHAPES}Shape")]
        );
        assert_eq!(
            square.doc_markdown,
            "A square that is painted like a [Circle](dx:scala:shapes:dx.fixture.shapes.Circle)."
        );
    }

    #[test]
    fn without_the_dependency_shard_links_degrade_to_code() {
        let paint = shard("DX_PAINT_NODEP_SHARD").unwrap();
        validate_shard(&paint).expect("validate_shard passes");
        let square = symbol(&paint, "scala:paint:dx.fixture.paint.Square").unwrap();
        assert!(
            square
                .relations
                .as_ref()
                .is_none_or(|reader| reader.implements.is_empty())
        );
        assert_eq!(
            square.doc_markdown,
            "A square that is painted like a `Circle`."
        );
    }

    #[test]
    fn the_adapter_fails_on_a_type_error_and_writes_nothing() {
        let driver = Driver::new("scala-broken");
        let source = driver.source(
            "Broken.scala",
            "package broken\n\n/** Broken. */\nobject Broken {\n  def value: Missing = ???\n}\n",
        );
        let (code, stderr) = driver.run(&driver.manifest(&[source]), &driver.classpath(&[]));
        assert_eq!(code, 1i32, "{stderr}");
        assert!(stderr.contains("Missing"), "{stderr}");
        assert!(!driver.out().exists());
    }

    #[test]
    fn the_adapter_drops_the_library_own_jars_from_the_classpath() {
        let driver = Driver::new("scala-own");
        let manifest = driver.manifest(&[dx_testing::env_file("DX_SHAPE_SCALA")]);
        let (code, stderr) =
            driver.run_owning(&manifest, &driver.classpath(&["own.jar"]), &["own.jar"]);
        assert_eq!(code, 0i32, "{stderr}");
        assert!(driver.out().exists());
    }

    #[test]
    fn the_adapter_fails_on_a_missing_source_or_classpath_jar() {
        let driver = Driver::new("scala-missing");
        let nope = driver.dir.join("Nope.scala");
        let (code, stderr) = driver.run(&driver.manifest(&[nope]), &driver.classpath(&[]));
        assert_eq!(code, 1i32, "{stderr}");
        assert!(stderr.contains("missing source"), "{stderr}");
        let manifest = driver.manifest(&[dx_testing::env_file("DX_SHAPE_SCALA")]);
        let (jar_code, jar_stderr) = driver.run(&manifest, &driver.classpath(&["no-such.jar"]));
        assert_eq!(jar_code, 1i32, "{jar_stderr}");
        assert!(
            jar_stderr.contains("missing classpath entry"),
            "{jar_stderr}"
        );
        assert!(!driver.out().exists());
    }

    #[test]
    fn an_empty_public_api_fails_and_writes_nothing() {
        let driver = Driver::new("scala-empty");
        let source = driver.source(
            "Hidden.scala",
            "package hidden\n\nprivate[hidden] class Hidden\n",
        );
        let manifest = driver.manifest(&[source]);
        let (code, stderr) = driver.run(&manifest, &driver.classpath(&[]));
        assert_eq!(code, 1i32, "{stderr}");
        assert!(stderr.contains("no public declarations"), "{stderr}");
        assert!(!driver.out().exists());
    }

    #[test]
    fn the_release_jar_fails_on_an_empty_public_api_and_writes_nothing() {
        let driver = Driver::new("scala-release-empty");
        let source = driver.source(
            "Hidden.scala",
            "package hidden\n\nprivate[hidden] class Hidden\n",
        );
        let manifest = driver.manifest(&[source]);
        let (code, stderr) = driver.run_with(
            "DX_SCALADOC_EXTRACT_RELEASE",
            &manifest,
            &driver.classpath(&[]),
        );
        assert_eq!(code, 1i32, "{stderr}");
        assert!(stderr.contains("no public declarations"), "{stderr}");
        assert!(!driver.out().exists());
    }
}
