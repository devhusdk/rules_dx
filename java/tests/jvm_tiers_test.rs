//! Reads the real JVM tier files and the pinned tools' own rule lists, and compares exact rule sets.
//!
//! Strict is "every rule of the pinned tool minus the documented exclusions", so a tool upgrade
//! that adds a rule fails here until the rule is either picked up or excluded with a reason.
use std::collections::BTreeSet;
use std::io::Read;

use dx_testing::{env_file, env_files, resolve_runfiles};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

type Set = BTreeSet<String>;

/// PMD rules strict leaves out. Each one is incorrect to enforce next to another strict check.
const PMD_EXCLUDED: &[(&str, &str)] = &[
    (
        "codestyle/AtLeastOneConstructor",
        "contradicts UnnecessaryConstructor",
    ),
    (
        "codestyle/LocalVariableDeclarationShouldBeAtStartOfBlock",
        "contradicts PrematureDeclaration and VariableDeclarationUsageDistance",
    ),
    (
        "design/LoosePackageCoupling",
        "needs a package list to do anything",
    ),
    (
        "errorprone/WrongTestAnnotation",
        "by default it accepts only JUnit Jupiter",
    ),
];

/// detekt rules strict leaves off.
const DETEKT_EXCLUDED: &[(&str, &str)] = &[(
    "comments/AbsentOrWrongFileLicense",
    "needs a license template the repo does not have",
)];

const PMD_STANDARD: &[&str] = &[
    "bestpractices/AvoidMessageDigestField",
    "bestpractices/CheckResultSet",
    "bestpractices/DoubleBraceInitialization",
    "bestpractices/NonExhaustiveSwitch",
    "bestpractices/PrimitiveWrapperInstantiation",
    "bestpractices/PreserveStackTrace",
    "bestpractices/RelianceOnDefaultCharset",
    "bestpractices/UnusedAssignment",
    "bestpractices/UnusedFormalParameter",
    "bestpractices/UnusedLabel",
    "bestpractices/UnusedLocalVariable",
    "bestpractices/UnusedPrivateField",
    "bestpractices/UnusedPrivateMethod",
    "design/DoNotExtendJavaLangError",
    "errorprone/AssertEqualsArgumentOrder",
    "errorprone/AssignmentInOperand",
    "errorprone/AssignmentToNonFinalStatic",
    "errorprone/AvoidAccessibilityAlteration",
    "errorprone/AvoidBranchingStatementAsLastInLoop",
    "errorprone/AvoidCallingFinalize",
    "errorprone/AvoidCatchingGenericException",
    "errorprone/AvoidDecimalLiteralsInBigDecimalConstructor",
    "errorprone/AvoidInstanceofChecksInCatchClause",
    "errorprone/AvoidMultipleUnaryOperators",
    "errorprone/AvoidUsingOctalValues",
    "errorprone/BrokenNullCheck",
    "errorprone/ClassCastExceptionWithToArray",
    "errorprone/CloneMethodMustBePublic",
    "errorprone/CloneMethodMustImplementCloneable",
    "errorprone/CloneMethodReturnTypeMustMatchClassName",
    "errorprone/CloseResource",
    "errorprone/CollectionTypeMismatch",
    "errorprone/CompareObjectsWithEquals",
    "errorprone/ConstructorCallsOverridableMethod",
    "errorprone/ComparisonWithNaN",
    "errorprone/ConfusingArgumentToVarargsMethod",
    "errorprone/DetachedTestCase",
    "errorprone/DoNotCallGarbageCollectionExplicitly",
    "errorprone/DoNotExtendJavaLangThrowable",
    "errorprone/DoNotThrowExceptionInFinally",
    "errorprone/DontUseFloatTypeForLoopIndices",
    "errorprone/EmptyCatchBlock",
    "errorprone/EmptyFinalizer",
    "errorprone/EqualsNull",
    "errorprone/FinalizeDoesNotCallSuperFinalize",
    "errorprone/IdempotentOperations",
    "errorprone/IdenticalConditionalBranches",
    "errorprone/ImplicitSwitchFallThrough",
    "errorprone/InstantiationToGetClass",
    "errorprone/InvalidLogMessageFormat",
    "errorprone/JumbledIncrementer",
    "errorprone/JUnitSpelling",
    "errorprone/JUnitStaticSuite",
    "errorprone/MisplacedNullCheck",
    "errorprone/MissingStaticMethodInNonInstantiatableClass",
    "errorprone/NonCaseLabelInSwitch",
    "errorprone/NonStaticInitializer",
    "errorprone/OverrideBothEqualsAndHashcode",
    "errorprone/OverrideBothEqualsAndHashCodeOnComparable",
    "errorprone/ProperCloneImplementation",
    "errorprone/ReturnFromFinallyBlock",
    "errorprone/SimpleDateFormatNeedsLocale",
    "errorprone/SingletonClassReturningNewInstance",
    "errorprone/StringBufferInstantiationWithChar",
    "errorprone/SuspiciousEqualsMethodName",
    "errorprone/SuspiciousHashcodeMethodName",
    "errorprone/SuspiciousOctalEscape",
    "errorprone/UnconditionalIfStatement",
    "errorprone/UnnecessaryBooleanAssertion",
    "errorprone/UnnecessaryConversionTemporary",
    "errorprone/UnusedNullCheckInEquals",
    "errorprone/UseEqualsToCompareStrings",
    "errorprone/UseLocaleWithCaseConversions",
    "errorprone/UseProperClassLoader",
    "multithreading/AvoidThreadGroup",
    "multithreading/DontCallThreadRun",
    "multithreading/DoubleCheckedLocking",
    "multithreading/NonThreadSafeSingleton",
    "multithreading/OverridingThreadRun",
    "multithreading/UnsynchronizedStaticFormatter",
    "multithreading/UseNotifyAllInsteadOfNotify",
    "security/HardCodedCryptoKey",
    "security/InsecureCryptoIv",
];

const DETEKT_STANDARD: &[&str] = &[
    "coroutines/GlobalCoroutineUsage",
    "coroutines/SleepInsteadOfDelay",
    "coroutines/SuspendFunSwallowedCancellation",
    "coroutines/SuspendFunWithCoroutineScopeReceiver",
    "coroutines/SuspendFunWithFlowReturnType",
    "empty-blocks/EmptyCatchBlock",
    "empty-blocks/EmptyDoWhileBlock",
    "empty-blocks/EmptyElseBlock",
    "empty-blocks/EmptyFinallyBlock",
    "empty-blocks/EmptyForBlock",
    "empty-blocks/EmptyIfBlock",
    "empty-blocks/EmptyTryBlock",
    "empty-blocks/EmptyWhenBlock",
    "empty-blocks/EmptyWhileBlock",
    "exceptions/ExceptionRaisedInUnexpectedLocation",
    "exceptions/InstanceOfCheckForException",
    "exceptions/NotImplementedDeclaration",
    "exceptions/ObjectExtendsThrowable",
    "exceptions/PrintStackTrace",
    "exceptions/ReturnFromFinally",
    "exceptions/SwallowedException",
    "exceptions/ThrowingExceptionFromFinally",
    "exceptions/ThrowingExceptionInMain",
    "potential-bugs/AvoidReferentialEquality",
    "potential-bugs/CastNullableToNonNullableType",
    "potential-bugs/CastToNullableType",
    "potential-bugs/Deprecation",
    "potential-bugs/DontDowncastCollectionTypes",
    "potential-bugs/ElseCaseInsteadOfExhaustiveWhen",
    "potential-bugs/EqualsAlwaysReturnsTrueOrFalse",
    "potential-bugs/EqualsWithHashCodeExist",
    "potential-bugs/ExitOutsideMain",
    "potential-bugs/ExplicitGarbageCollectionCall",
    "potential-bugs/HasPlatformType",
    "potential-bugs/IgnoredReturnValue",
    "potential-bugs/ImplicitDefaultLocale",
    "potential-bugs/InvalidRange",
    "potential-bugs/IteratorHasNextCallsNextMethod",
    "potential-bugs/IteratorNotThrowingNoSuchElementException",
    "potential-bugs/MapGetWithNotNullAssertionOperator",
    "potential-bugs/NullCheckOnMutableProperty",
    "potential-bugs/NullableToStringCall",
    "potential-bugs/PropertyUsedBeforeDeclaration",
    "potential-bugs/UnconditionalJumpStatementInLoop",
    "potential-bugs/UnreachableCatchBlock",
    "potential-bugs/UnreachableCode",
    "potential-bugs/UnsafeCallOnNullableType",
    "potential-bugs/UnsafeCast",
    "potential-bugs/UnusedUnaryOperator",
    "potential-bugs/UselessPostfixExpression",
    "potential-bugs/WrongEqualsTypeParameter",
    "style/EqualsNullCall",
    "style/SerialVersionUIDInSerializableClass",
    "style/UnusedPrivateClass",
    "style/UnusedPrivateMember",
    "style/UnusedPrivateProperty",
];

fn tier(path: &str) -> String {
    let file = resolve_runfiles(&format!("_main/core/quality/tiers/{path}"));
    std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn jar_entry(jar: &std::path::Path, name: &str) -> String {
    let file = std::fs::File::open(jar).unwrap_or_else(|error| panic!("{jar:?}: {error}"));
    let mut archive = zip::ZipArchive::new(file).unwrap_or_else(|error| panic!("{jar:?}: {error}"));
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap_or_else(|error| panic!("{jar:?} lacks {name}: {error}"))
        .read_to_string(&mut text)
        .unwrap_or_else(|error| panic!("{jar:?}: {name}: {error}"));
    text
}

fn attribute(element: &BytesStart<'_>, key: &str) -> Option<String> {
    element.attributes().find_map(|attr| {
        let attr = attr.unwrap_or_else(|error| panic!("bad attribute: {error}"));
        (attr.key.as_ref() == key.as_bytes()).then(|| {
            attr.normalized_value(XmlVersion::Implicit1_0)
                .unwrap_or_else(|error| panic!("bad {key} value: {error}"))
                .into_owned()
        })
    })
}

/// The `<rule>` elements that sit directly under `<ruleset>`, as `(attribute, deprecated)`.
fn ruleset_rules(xml: &str, key: &str) -> Vec<(String, bool)> {
    let mut reader = Reader::from_str(xml);
    let (mut depth, mut rules) = (0_usize, Vec::new());
    loop {
        let event = reader
            .read_event()
            .unwrap_or_else(|error| panic!("bad XML: {error}"));
        let (element, opens) = match &event {
            Event::Start(element) => (Some(element), true),
            Event::Empty(element) => (Some(element), false),
            Event::End(_) => {
                depth -= 1;
                (None, false)
            }
            Event::Eof => return rules,
            Event::Text(_)
            | Event::CData(_)
            | Event::Comment(_)
            | Event::Decl(_)
            | Event::PI(_)
            | Event::DocType(_)
            | Event::GeneralRef(_) => (None, false),
        };
        if let Some(element) = element {
            if depth == 1 && element.name().as_ref() == b"rule" {
                let value = attribute(element, key)
                    .unwrap_or_else(|| panic!("<rule> without a {key} attribute"));
                let deprecated = attribute(element, "deprecated").as_deref() == Some("true");
                rules.push((value, deprecated));
            }
            if opens {
                depth += 1;
            }
        }
    }
}

fn pmd_jar() -> std::path::PathBuf {
    env_files("PMD_JARS")
        .into_iter()
        .find(|jar| {
            jar.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("pmd-java-"))
        })
        .expect("the PMD distribution has pmd-java")
}

fn pmd_tier(file: &str) -> Vec<String> {
    ruleset_rules(&tier(file), "ref")
        .into_iter()
        .map(|(reference, _)| {
            reference
                .strip_prefix("category/java/")
                .and_then(|rest| rest.split_once(".xml/"))
                .map(|(category, rule)| format!("{category}/{rule}"))
                .unwrap_or_else(|| panic!("{file}: unexpected rule reference {reference}"))
        })
        .collect()
}

fn unique(rules: Vec<String>, what: &str) -> Set {
    let count = rules.len();
    let set: Set = rules.into_iter().collect();
    assert_eq!(set.len(), count, "{what} lists a rule twice");
    set
}

fn strings(list: &[&str]) -> Set {
    list.iter().map(|rule| (*rule).to_owned()).collect()
}

fn diff(left: &Set, right: &Set) -> Vec<String> {
    left.difference(right).cloned().collect()
}

fn pmd_all_rules() -> Set {
    let jar = pmd_jar();
    let mut all = Set::new();
    for category in [
        "bestpractices",
        "codestyle",
        "design",
        "documentation",
        "errorprone",
        "multithreading",
        "performance",
        "security",
    ] {
        let xml = jar_entry(&jar, &format!("category/java/{category}.xml"));
        for (name, deprecated) in ruleset_rules(&xml, "name") {
            if !deprecated {
                all.insert(format!("{category}/{name}"));
            }
        }
    }
    all
}

#[test]
fn pmd_strict_is_every_rule_of_the_pinned_pmd_minus_the_documented_exclusions() {
    let all = pmd_all_rules();
    assert!(all.len() > 250, "read only {} PMD rules", all.len());
    let excluded = PMD_EXCLUDED
        .iter()
        .map(|(rule, _)| (*rule).to_owned())
        .collect();
    let strict = unique(pmd_tier("pmd/strict.xml"), "strict PMD");
    assert_eq!(
        diff(&excluded, &all),
        Vec::<String>::new(),
        "excluded rules PMD lacks"
    );
    assert_eq!(
        diff(&all, &strict),
        diff(&excluded, &Set::new()),
        "strict misses rules"
    );
    assert_eq!(
        diff(&strict, &all),
        Vec::<String>::new(),
        "strict lists unknown rules"
    );
}

#[test]
fn pmd_standard_is_the_exact_bug_only_list() {
    let standard = unique(pmd_tier("pmd/standard.xml"), "standard PMD");
    let strict = unique(pmd_tier("pmd/strict.xml"), "strict PMD");
    assert_eq!(standard, strings(PMD_STANDARD));
    assert_eq!(
        diff(&standard, &strict),
        Vec::<String>::new(),
        "standard is not inside strict"
    );
    assert!(standard.len() < strict.len());
    for style in ["codestyle/", "documentation/"] {
        assert!(
            !standard.iter().any(|rule| rule.starts_with(style)),
            "standard has {style}"
        );
    }
}

/// `ruleset/Rule` for every rule that a detekt config maps, with whether it is active.
fn detekt_rules(text: &str, what: &str) -> Vec<(String, bool)> {
    let document: yaml_serde::Value =
        yaml_serde::from_str(text).unwrap_or_else(|error| panic!("{what}: {error}"));
    let mut rules = Vec::new();
    for (ruleset, body) in document.as_mapping().expect("detekt config is a mapping") {
        let ruleset = ruleset.as_str().expect("ruleset names are strings");
        if [
            "build",
            "config",
            "processors",
            "console-reports",
            "output-reports",
        ]
        .contains(&ruleset)
        {
            continue;
        }
        for (rule, settings) in body.as_mapping().into_iter().flatten() {
            let Some(active) = settings.get("active") else {
                continue;
            };
            let rule = rule.as_str().expect("rule names are strings");
            rules.push((format!("{ruleset}/{rule}"), active.as_bool() == Some(true)));
        }
    }
    rules
}

fn active(rules: &[(String, bool)]) -> Set {
    rules
        .iter()
        .filter(|(_, on)| *on)
        .map(|(rule, _)| rule.clone())
        .collect()
}

fn detekt_tier(file: &str) -> Vec<(String, bool)> {
    detekt_rules(&tier(file), file)
}

#[test]
fn detekt_strict_is_every_rule_of_the_pinned_detekt_minus_the_documented_exclusions() {
    let default = detekt_rules(
        &jar_entry(&env_file("DETEKT_JAR"), "default-detekt-config.yml"),
        "default detekt config",
    );
    let all: Set = default.iter().map(|(rule, _)| rule.clone()).collect();
    assert!(all.len() > 200, "read only {} detekt rules", all.len());
    let strict = detekt_tier("detekt/strict.yml");
    assert_eq!(
        unique(
            strict.iter().map(|(rule, _)| rule.clone()).collect(),
            "strict detekt"
        ),
        all,
        "strict detekt does not configure exactly the pinned rules"
    );
    let excluded: Set = DETEKT_EXCLUDED
        .iter()
        .map(|(rule, _)| (*rule).to_owned())
        .collect();
    assert_eq!(diff(&all, &active(&strict)), diff(&excluded, &Set::new()));
    assert!(tier("detekt/strict.yml").contains("warningsAsErrors: true"));
}

#[test]
fn detekt_standard_is_the_exact_bug_only_list() {
    let standard = detekt_tier("detekt/standard.yml");
    let strict = detekt_tier("detekt/strict.yml");
    assert_eq!(active(&standard), strings(DETEKT_STANDARD));
    assert_eq!(
        diff(&active(&standard), &active(&strict)),
        Vec::<String>::new()
    );
    // Standard configures the same rules as strict; it only has fewer of them on.
    let names =
        |rules: &[(String, bool)]| -> Set { rules.iter().map(|(rule, _)| rule.clone()).collect() };
    assert_eq!(names(&standard), names(&strict));
}

/// The rules and `Key.option = value` settings of a scalafix `.conf`, read line by line.
fn scalafix(file: &str) -> (Set, Set) {
    let (mut rules, mut settings, mut inside) = (Set::new(), Set::new(), false);
    for line in tier(file)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        match line {
            "rules = [" => inside = true,
            "]" => inside = false,
            _ if inside => {
                rules.insert(line.to_owned());
            }
            _ => {
                settings.insert(line.to_owned());
            }
        }
    }
    (rules, settings)
}

#[test]
fn scalafix_strict_adds_syntax_bans_standard_leaves_out() {
    let ((standard_rules, standard), (strict_rules, strict)) = (
        scalafix("scalafix/standard.conf"),
        scalafix("scalafix/strict.conf"),
    );
    assert_eq!(
        standard_rules,
        strings(&[
            "RemoveUnused",
            "DisableSyntax",
            "LeakingImplicitClassVal",
            "NoValInForComprehension",
            "NoAutoTupling",
        ])
    );
    assert_eq!(
        diff(&strict_rules, &standard_rules),
        [
            "ExplicitResultTypes",
            "OrganizeImports",
            "ProcedureSyntax",
            "RedundantSyntax"
        ]
    );
    assert_eq!(diff(&standard_rules, &strict_rules), Vec::<String>::new());
    assert_eq!(
        standard,
        strings(&[
            "DisableSyntax.noFinalize = true",
            "DisableSyntax.noReturns = true",
            "DisableSyntax.noValInAbstract = true",
        ])
    );
    let options = [
        "noAsInstanceOf",
        "noContravariantTypes",
        "noCovariantTypes",
        "noDefaultArgs",
        "noFinalVal",
        "noImplicitConversion",
        "noImplicitObject",
        "noIsInstanceOf",
        "noNulls",
        "noSemicolons",
        "noTabs",
        "noThrows",
        "noUniversalEquality",
        "noValPatterns",
        "noVars",
        "noWhileLoops",
        "noXml",
    ];
    let mut added: Set = options
        .iter()
        .map(|option| format!("DisableSyntax.{option} = true"))
        .collect();
    added.insert("OrganizeImports.removeUnused = false".to_owned());
    assert_eq!(
        diff(&strict, &standard),
        added.into_iter().collect::<Vec<_>>()
    );
    assert_eq!(diff(&standard, &strict), Vec::<String>::new());
}
