use super::*;

const FILE_XML: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='no'?>
<doxygen version="1.18.0">
  <compounddef id="shapes_8h" kind="file" language="C++">
    <compoundname>shapes.h</compoundname>
    <sectiondef kind="define">
      <memberdef kind="define" id="m_max" prot="public" static="no">
        <name>SHAPES_MAX</name>
        <initializer>64</initializer>
        <briefdescription></briefdescription>
        <detaileddescription><para>Maximum &amp; limit. </para></detaileddescription>
        <location file="include/shapes.h" line="11" column="9"/>
      </memberdef>
    </sectiondef>
    <sectiondef kind="enum">
      <memberdef kind="enum" id="m_kind" prot="public" static="no" strong="no">
        <type></type>
        <name>shape_kind</name>
        <enumvalue id="v_circle" prot="public"><name>SHAPE_CIRCLE</name><briefdescription></briefdescription><detaileddescription><para>A circle. </para></detaileddescription></enumvalue>
        <enumvalue id="v_square" prot="public"><name>SHAPE_SQUARE</name><initializer>= 2</initializer><briefdescription></briefdescription><detaileddescription></detaileddescription></enumvalue>
        <briefdescription></briefdescription>
        <detaileddescription><para>Kind of a shape. </para></detaileddescription>
        <location file="include/shapes.h" line="14" column="1"/>
      </memberdef>
    </sectiondef>
    <sectiondef kind="func">
      <memberdef kind="function" id="m_area" prot="public" static="no" const="no" explicit="no" inline="no" virt="non-virtual">
        <type>double</type>
        <definition>double circle_area</definition>
        <argsstring>(double radius)</argsstring>
        <name>circle_area</name>
        <param><type>double</type><declname>radius</declname></param>
        <briefdescription></briefdescription>
        <detaileddescription><para>Area of a circle. <parameterlist kind="param"><parameteritem><parameternamelist><parametername>radius</parametername></parameternamelist><parameterdescription><para>The radius. </para></parameterdescription></parameteritem></parameterlist><simplesect kind="return"><para>The area. </para></simplesect></para></detaileddescription>
        <location file="include/shapes.h" line="30" column="8" declfile="include/shapes.h" declline="30" declcolumn="8"/>
      </memberdef>
      <memberdef kind="function" id="m_add" prot="public" static="no" const="no" explicit="no" inline="no" virt="non-virtual">
        <type>int</type>
        <definition>int add</definition>
        <argsstring>(int a, int b)</argsstring>
        <name>add</name>
        <param><type>int</type><declname>a</declname></param>
        <param><type>int</type><declname>b</declname></param>
        <briefdescription></briefdescription>
        <detaileddescription></detaileddescription>
        <location file="include/shapes.h" line="33" column="5"/>
      </memberdef>
      <memberdef kind="function" id="m_private" prot="public" static="no" const="no" explicit="no" inline="no" virt="non-virtual">
        <type>int</type>
        <definition>int elsewhere</definition>
        <argsstring>()</argsstring>
        <name>elsewhere</name>
        <briefdescription></briefdescription>
        <detaileddescription></detaileddescription>
        <location file="include/other.h" line="1" column="5"/>
      </memberdef>
    </sectiondef>
  </compounddef>
</doxygen>"#;

const CLASS_XML: &str = r#"<doxygen version="1.18.0">
  <compounddef id="classgeo_1_1Shape" kind="class" language="C++" prot="public" abstract="yes">
    <compoundname>geo::Shape</compoundname>
    <basecompoundref refid="classgeo_1_1Base" prot="public" virt="non-virtual">geo::Base</basecompoundref>
    <sectiondef kind="public-func">
      <memberdef kind="function" id="c_area" prot="public" static="no" const="yes" explicit="no" inline="no" virt="pure-virtual">
        <type>double</type>
        <definition>virtual double geo::Shape::area</definition>
        <argsstring>() const =0</argsstring>
        <name>area</name>
        <briefdescription><para>Area.</para></briefdescription>
        <detaileddescription><para>See <ref refid="x" kindref="member">scale</ref> and <computeroutput>x</computeroutput>.</para></detaileddescription>
        <location file="include/shapes.h" line="45" column="3"/>
      </memberdef>
    </sectiondef>
    <sectiondef kind="private-attrib">
      <memberdef kind="variable" id="c_hidden" prot="private" static="no" mutable="no">
        <type>int</type><name>hidden</name><argsstring></argsstring>
        <briefdescription></briefdescription><detaileddescription></detaileddescription>
        <location file="include/shapes.h" line="50" column="7"/>
      </memberdef>
    </sectiondef>
    <briefdescription><para>A shape.</para></briefdescription>
    <detaileddescription></detaileddescription>
    <location file="include/shapes.h" line="40" column="1" bodyfile="include/shapes.h" bodystart="40" bodyend="51"/>
  </compounddef>
</doxygen>"#;

const BASE_XML: &str = r#"<doxygen version="1.18.0">
  <compounddef id="classgeo_1_1Base" kind="class" language="C++" prot="public">
    <compoundname>geo::Base</compoundname>
    <briefdescription><para>Base.</para></briefdescription>
    <detaileddescription></detaileddescription>
    <location file="include/shapes.h" line="38" column="1"/>
  </compounddef>
</doxygen>"#;

const NAMESPACE_XML: &str = r#"<doxygen version="1.18.0">
  <compounddef id="namespacegeo" kind="namespace" language="C++">
    <compoundname>geo</compoundname>
    <briefdescription><para>Geometry.</para></briefdescription>
    <detaileddescription></detaileddescription>
    <location file="include/shapes.h" line="37" column="1"/>
  </compounddef>
</doxygen>"#;

const MANIFEST: &str =
    "bazel-out/bin/include/shapes.h\tinclude/shapes.h\t1\ninclude/shapes.h\tinclude/shapes.h\t0\n";

fn shard() -> DocIr {
    convert(
        &[FILE_XML, CLASS_XML, BASE_XML, NAMESPACE_XML],
        MANIFEST,
        "shapes",
        "cc",
    )
    .expect("converts")
}

fn symbol<'a>(shard: &'a DocIr, id: &str) -> &'a Symbol {
    shard
        .symbols
        .iter()
        .find(|item| item.id == id)
        .unwrap_or_else(|| {
            panic!(
                "no {id} in {:?}",
                shard
                    .symbols
                    .iter()
                    .map(|item| &item.id)
                    .collect::<Vec<_>>()
            )
        })
}

#[test]
fn lists_public_symbols_in_id_order() {
    let shard = shard();
    let ids: Vec<&str> = shard.symbols.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "cc:shapes:SHAPES_MAX",
            "cc:shapes:add",
            "cc:shapes:circle_area",
            "cc:shapes:geo",
            "cc:shapes:geo.Base",
            "cc:shapes:geo.Shape",
            "cc:shapes:geo.Shape.area",
            "cc:shapes:shape_kind",
            "cc:shapes:shape_kind.SHAPE_CIRCLE",
            "cc:shapes:shape_kind.SHAPE_SQUARE",
        ]
    );
}

#[test]
fn skips_private_members_and_headers_outside_the_library() {
    let shard = shard();
    assert!(
        shard
            .symbols
            .iter()
            .all(|item| !item.id.ends_with("hidden"))
    );
    assert!(
        shard
            .symbols
            .iter()
            .all(|item| !item.id.ends_with("elsewhere"))
    );
}

#[test]
fn reads_function_params_returns_and_gaps() {
    let shard = shard();
    let area = symbol(&shard, "cc:shapes:circle_area");
    assert_eq!(area.kind, SymbolKind::Function as i32);
    assert_eq!(area.signature_text, "double circle_area(double radius)");
    assert_eq!(area.doc_markdown, "Area of a circle.");
    let radius = area.params.first().expect("radius");
    assert_eq!(radius.name, "radius");
    assert_eq!(radius.r#type, "double");
    assert_eq!(radius.doc, "The radius.");
    assert_eq!(
        area.returns.as_ref().map(|item| item.doc.as_str()),
        Some("The area.")
    );
    let add = symbol(&shard, "cc:shapes:add");
    let incomplete = add
        .extensions
        .iter()
        .find(|item| item.key == "cc.incomplete")
        .map(|error| String::from_utf8_lossy(&error.value).into_owned());
    assert_eq!(incomplete.as_deref(), Some("doc;params=a,b;return"));
}

#[test]
fn reads_macros_enums_and_values() {
    let shard = shard();
    let max = symbol(&shard, "cc:shapes:SHAPES_MAX");
    assert_eq!(max.kind, SymbolKind::Macro as i32);
    assert_eq!(max.signature_text, "#define SHAPES_MAX 64");
    assert_eq!(max.doc_markdown, "Maximum & limit.");
    let kind = symbol(&shard, "cc:shapes:shape_kind");
    assert_eq!(kind.kind, SymbolKind::Enum as i32);
    let square = symbol(&shard, "cc:shapes:shape_kind.SHAPE_SQUARE");
    assert_eq!(square.kind, SymbolKind::EnumVariant as i32);
    assert_eq!(square.signature_text, "SHAPE_SQUARE = 2");
    assert_eq!(
        square.relations.as_ref().map(|item| item.member_of.clone()),
        Some(vec!["cc:shapes:shape_kind".to_owned()])
    );
}

#[test]
fn nests_classes_and_methods_in_namespaces() {
    let shard = shard();
    let class = symbol(&shard, "cc:shapes:geo.Shape");
    let relations = class.relations.as_ref().expect("relations");
    assert_eq!(relations.member_of, ["cc:shapes:geo"]);
    assert_eq!(relations.implements, ["cc:shapes:geo.Base"]);
    assert_eq!(class.signature_text, "class geo::Shape");
    let method = symbol(&shard, "cc:shapes:geo.Shape.area");
    assert_eq!(method.kind, SymbolKind::Method as i32);
    assert_eq!(method.signature_text, "virtual double area() const =0");
    assert_eq!(method.doc_markdown, "Area.\n\nSee scale and `x`.");
    assert_eq!(method.display_name, "geo::Shape::area");
}

#[test]
fn keeps_source_locations_workspace_relative() {
    let shard = shard();
    let source = symbol(&shard, "cc:shapes:add")
        .source
        .clone()
        .expect("source");
    assert_eq!(source.file, "include/shapes.h");
    assert_eq!(source.line, 33);
}

#[test]
fn numbers_ids_that_collide() {
    let twice = FILE_XML.replace("<name>add</name>", "<name>circle_area</name>");
    let shard = convert(&[&twice], MANIFEST, "shapes", "cc").expect("converts");
    assert!(
        shard
            .symbols
            .iter()
            .any(|item| item.id == "cc:shapes:circle_area@2")
    );
}

#[test]
fn rejects_empty_and_bad_input() {
    type Case<'a> = (
        &'a [&'a str],
        &'a str,
        &'a str,
        &'a str,
        fn(&CcExtractError) -> bool,
        &'a str,
    );
    let cases: [Case<'_>; 7] = [
        (
            &[NAMESPACE_XML],
            MANIFEST,
            "shapes",
            "cc",
            |error| matches!(*error, CcExtractError::NoPublicApi { .. }),
            "Doxygen XML lists no public cc API of package 'shapes'",
        ),
        (
            &[FILE_XML],
            MANIFEST,
            "a:b",
            "cc",
            |error| matches!(*error, CcExtractError::InvalidPackage { .. }),
            "invalid package 'a:b'",
        ),
        (
            &[FILE_XML],
            MANIFEST,
            "shapes",
            "d",
            |error| matches!(*error, CcExtractError::UnknownLanguage { .. }),
            "unknown language 'd', expected cc or cuda",
        ),
        (
            &["<doxygen"],
            MANIFEST,
            "shapes",
            "cc",
            |error| matches!(*error, CcExtractError::MalformedXml { .. }),
            "Doxygen XML is malformed: ",
        ),
        (
            &["<other/>"],
            MANIFEST,
            "shapes",
            "cc",
            |error| matches!(*error, CcExtractError::WrongRoot { .. }),
            "Doxygen XML root is <other>, want <doxygen>",
        ),
        (
            &["<doxygen>&nope;</doxygen>"],
            MANIFEST,
            "shapes",
            "cc",
            |error| matches!(*error, CcExtractError::UnknownEntity { .. }),
            "Doxygen XML uses unknown entity &nope;",
        ),
        (
            &[FILE_XML],
            "broken line",
            "shapes",
            "cc",
            |error| matches!(*error, CcExtractError::Sources(_)),
            "bad srcs manifest line 'broken line'",
        ),
    ];
    for (documents, manifest, package, language, is_expected, message) in cases {
        let error = convert(documents, manifest, package, language).expect_err("expected an error");
        assert!(is_expected(&error), "{error:?}");
        let text = error.to_string();
        assert!(text.starts_with(message), "{text}");
    }
}

#[test]
fn run_reports_a_missing_xml_directory() {
    let scratch = dx_test_scratch::tempdir("cc-extract-missing-");
    let missing = scratch.path().join("missing");
    let options = Options {
        language: "cc".to_owned(),
        out: scratch.path().join("out.bin").display().to_string(),
        package: "shapes".to_owned(),
        srcs: scratch.path().join("srcs.tsv").display().to_string(),
        xml: missing.display().to_string(),
    };
    let error = run(&options).expect_err("missing directory");
    assert!(
        matches!(error, CcExtractError::Io(PathIoError::List { ref path, .. }) if *path == missing),
        "{error:?}"
    );
}

#[test]
fn parses_arguments() {
    let args: Vec<String> = [
        "--xml",
        "x",
        "--srcs",
        "s",
        "--package",
        "p",
        "--language",
        "cuda",
        "--out",
        "o",
    ]
    .iter()
    .map(|item| (*item).to_owned())
    .collect();
    let options = parse(&args).expect("parses");
    assert_eq!(options.language, "cuda");
}

#[test]
fn splits_qualified_names_outside_templates() {
    assert_eq!(segments("a::b<c::d>::e"), ["a", "b<c::d>", "e"]);
}

const OBJC_MANIFEST: &str = "greeter.h\tgreeter.h\t0\n";

const OBJC_CATEGORY_XML: &str = r#"<doxygen version="1.18.0">
  <compounddef id="categoryDXGreeter_07Extras_08" kind="category" language="Objective-C" prot="public">
    <compoundname>DXGreeter(Extras)</compoundname>
    <sectiondef kind="public-func">
      <memberdef kind="function" id="categoryDXGreeter_07Extras_08_1a7e" prot="public" static="no" virt="virtual">
        <type>void</type><argsstring>()</argsstring><name>shout</name>
        <qualifiedname>-[DXGreeter(Extras) shout]</qualifiedname>
        <location file="greeter.h" line="42" column="1"/>
      </memberdef>
    </sectiondef>
    <location file="greeter.h" line="40" column="12"/>
  </compounddef>
</doxygen>"#;

const OBJC_INTERFACE_XML: &str = r#"<doxygen version="1.18.0">
  <compounddef id="interfaceDXGreeter" kind="class" language="Objective-C" prot="public">
    <compoundname>DXGreeter</compoundname>
    <basecompoundref prot="public" virt="non-virtual">&lt;__covariant T&gt;</basecompoundref>
    <basecompoundref prot="public" virt="non-virtual">NSObject</basecompoundref>
    <basecompoundref refid="protocolDXGreeting-p" prot="public" virt="non-virtual">&lt;DXGreeting&gt;</basecompoundref>
    <sectiondef kind="property">
      <memberdef kind="property" id="interfaceDXGreeter_1a13" prot="public" static="no" writable="no" accessor="copy">
        <type>NSString *</type><argsstring></argsstring><name>tone</name><read>spokenTone</read>
        <location file="greeter.h" line="31" column="11"/>
      </memberdef>
    </sectiondef>
    <sectiondef kind="public-static-func">
      <memberdef kind="function" id="interfaceDXGreeter_1abe" prot="public" static="yes" virt="virtual">
        <type>instancetype</type><argsstring>(NSString *name,[tone] DXTone tone)</argsstring><name>greeterWithName:tone:</name>
        <qualifiedname>+[DXGreeter greeterWithName:tone:]</qualifiedname>
        <param><type>NSString *</type><declname>name</declname></param>
        <param><attributes>[tone]</attributes><type>DXTone</type><declname>tone</declname></param>
        <location file="greeter.h" line="35" column="1"/>
      </memberdef>
      <memberdef kind="function" id="interfaceDXGreeter_1abf" prot="public" static="no" virt="virtual">
        <type>void</type><argsstring>(NSString *format,[,] ...)</argsstring><name>say:</name>
        <qualifiedname>-[DXGreeter say:]</qualifiedname>
        <param><type>NSString *</type><declname>format</declname></param>
        <param><attributes>[,]</attributes><type>...</type></param>
        <location file="greeter.h" line="36" column="1"/>
      </memberdef>
      <memberdef kind="function" id="interfaceDXGreeter_1a7e" prot="public" static="no" virt="virtual">
        <type>void</type><argsstring>()</argsstring><name>shout</name>
        <qualifiedname>-[DXGreeter shout]</qualifiedname>
        <location file="greeter.h" line="42" column="1"/>
      </memberdef>
    </sectiondef>
    <location file="greeter.h" line="29" column="12"/>
  </compounddef>
</doxygen>"#;

const OBJC_PROTOCOL_XML: &str = r#"<doxygen version="1.18.0">
  <compounddef id="protocolDXGreeting-p" kind="protocol" language="Objective-C" prot="public">
    <compoundname>DXGreeting-p</compoundname>
    <basecompoundref prot="public" virt="non-virtual">&lt;NSObject&gt;</basecompoundref>
    <location file="greeter.h" line="18" column="11"/>
  </compounddef>
</doxygen>"#;

const OBJC_STRUCT_XML: &str = r#"<doxygen version="1.18.0">
  <compounddef id="structDXPoint" kind="struct" language="Objective-C" prot="public">
    <compoundname>DXPoint</compoundname>
    <sectiondef kind="protected-attrib">
      <memberdef kind="variable" id="structDXPoint_1a1e" prot="protected" static="no">
        <type>double</type><argsstring></argsstring><name>x</name>
        <location file="greeter.h" line="4" column="1"/>
      </memberdef>
    </sectiondef>
    <location file="greeter.h" line="3" column="1"/>
  </compounddef>
</doxygen>"#;

const QT_XML: &str = r#"<doxygen version="1.18.0">
  <compounddef id="classTicker" kind="class" language="C++" prot="public">
    <compoundname>Ticker</compoundname>
    <sectiondef kind="property">
      <memberdef kind="property" id="classTicker_1aa" prot="public" static="no" writable="yes">
        <type>int</type><argsstring></argsstring><name>count</name><read>count</read><write>setCount</write>
        <location file="ticker.h" line="8" column="3"/>
      </memberdef>
    </sectiondef>
    <sectiondef kind="public-slot">
      <memberdef kind="slot" id="classTicker_1a2" prot="public" static="no" virt="non-virtual">
        <type>void</type><argsstring>()</argsstring><name>tick</name>
        <location file="ticker.h" line="17" column="8"/>
      </memberdef>
    </sectiondef>
    <sectiondef kind="private-slot">
      <memberdef kind="slot" id="classTicker_1ad" prot="private" static="no" virt="non-virtual">
        <type>void</type><argsstring>()</argsstring><name>hidden</name>
        <location file="ticker.h" line="22" column="8"/>
      </memberdef>
    </sectiondef>
    <sectiondef kind="signal">
      <memberdef kind="signal" id="classTicker_1a4" prot="public" static="no" virt="non-virtual">
        <type>void</type><argsstring>(int count)</argsstring><name>ticked</name>
        <param><type>int</type><declname>count</declname></param>
        <location file="ticker.h" line="20" column="8"/>
      </memberdef>
    </sectiondef>
    <location file="ticker.h" line="4" column="1"/>
  </compounddef>
</doxygen>"#;

fn signatures(documents: &[&str], manifest: &str) -> Vec<(String, SymbolKind, String)> {
    convert(documents, manifest, "lib", "cc")
        .expect("convert")
        .symbols
        .into_iter()
        .map(|item| (item.id.clone(), item.kind(), item.signature_text))
        .collect()
}

fn expected(rows: &[(&str, SymbolKind, &str)]) -> Vec<(String, SymbolKind, String)> {
    rows.iter()
        .map(|&(id, kind, signature)| (format!("cc:lib:{id}"), kind, signature.to_owned()))
        .collect()
}

#[test]
fn reads_objective_c_types_as_declared() {
    let documents = [
        OBJC_CATEGORY_XML,
        OBJC_INTERFACE_XML,
        OBJC_PROTOCOL_XML,
        OBJC_STRUCT_XML,
    ];
    let extras = escape_segment("DXGreeter(Extras)");
    let make = escape_segment("greeterWithName:tone:");
    let say = escape_segment("say:");
    let mut want = expected(&[
        (
            "DXGreeter",
            SymbolKind::Class,
            "@interface DXGreeter<__covariant T> : NSObject <DXGreeting>",
        ),
        (&extras, SymbolKind::Class, "@interface DXGreeter (Extras)"),
        (
            &format!("DXGreeter.{make}"),
            SymbolKind::Method,
            "+ (instancetype)greeterWithName:(NSString *)name tone:(DXTone)tone",
        ),
        (
            &format!("DXGreeter.{say}"),
            SymbolKind::Method,
            "- (void)say:(NSString *)format, ...",
        ),
        ("DXGreeter.shout", SymbolKind::Method, "- (void)shout"),
        (
            "DXGreeter.tone",
            SymbolKind::Property,
            "@property (copy, readonly, getter=spokenTone) NSString * tone",
        ),
        (
            "DXGreeting",
            SymbolKind::Interface,
            "@protocol DXGreeting <NSObject>",
        ),
        ("DXPoint", SymbolKind::Class, "struct DXPoint"),
        ("DXPoint.x", SymbolKind::Field, "double x"),
    ]);
    want.sort_by(|left, right| left.0.cmp(&right.0));
    assert_eq!(signatures(&documents, OBJC_MANIFEST), want);
}

#[test]
fn reads_a_category_on_a_type_of_another_library() {
    let extras = escape_segment("DXGreeter(Extras)");
    assert_eq!(
        signatures(&[OBJC_CATEGORY_XML], OBJC_MANIFEST),
        expected(&[
            (&extras, SymbolKind::Class, "@interface DXGreeter (Extras)"),
            (
                &format!("{extras}.shout"),
                SymbolKind::Method,
                "- (void)shout"
            ),
        ])
    );
}

#[test]
fn reads_qt_properties_signals_and_public_slots() {
    assert_eq!(
        signatures(&[QT_XML], "ticker.h\tticker.h\t0\n"),
        expected(&[
            ("Ticker", SymbolKind::Class, "class Ticker"),
            (
                "Ticker.count",
                SymbolKind::Property,
                "Q_PROPERTY(int count READ count WRITE setCount)"
            ),
            ("Ticker.tick", SymbolKind::Method, "void tick()"),
            (
                "Ticker.ticked",
                SymbolKind::Method,
                "void ticked(int count)"
            ),
        ])
    );
}
