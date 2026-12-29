use super::declares_scala_2;

#[test]
fn only_a_scala_2_runner_dialect_without_source3_is_scala_2() {
    let cases = [
        ("runner.dialect = Scala213\n", true),
        ("runner.dialect: \"scala212\" # cross built\n", true),
        (
            "version = 3.11.5\nrunner {\n  dialect = scala213\n}\n",
            true,
        ),
        ("{\n  runner { dialect = scala213 }\n}\n", true),
        ("runner.dialect = scala3\nrunner.dialect = scala213\n", true),
        ("runner.dialect = scala3\n", false),
        ("runner.dialect = scala213source3\n", false),
        ("// runner.dialect = scala213\n", false),
        ("maxColumn = 100\n", false),
        (
            "fileOverride {\n  \"glob:**/scala-2/**\" {\n    runner.dialect = scala213\n  }\n}\n",
            false,
        ),
    ];
    for (config, expected) in cases {
        assert_eq!(declares_scala_2(config.as_bytes()), expected, "{config}");
    }
}
