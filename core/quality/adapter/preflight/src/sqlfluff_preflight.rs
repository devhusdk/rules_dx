use std::borrow::Cow;
use std::sync::OnceLock;

pub const DIALECTS: &[&str] = &[
    "ansi",
    "athena",
    "bigquery",
    "clickhouse",
    "databricks",
    "db2",
    "doris",
    "duckdb",
    "exasol",
    "flink",
    "greenplum",
    "hive",
    "impala",
    "mariadb",
    "materialize",
    "mysql",
    "oracle",
    "postgres",
    "redshift",
    "snowflake",
    "soql",
    "sparksql",
    "sqlite",
    "starrocks",
    "teradata",
    "trino",
    "tsql",
    "vertica",
];

pub const TEMPLATERS: &[&str] = &["raw", "jinja", "placeholder"];

const BANNED_KEYS: &[&str] = &[
    "library_path",
    "load_macros_from_path",
    "loader_search_path",
];

const PYTHON_LINE_BREAKS: &[char] = &[
    '\n', '\r', '\u{b}', '\u{c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2028}', '\u{2029}',
];

const CONFIG_LINE_BREAKS: &[char] = &['\n', '\r'];

const BANNED_SECTIONS: &[&str] = &["sqlfluff:templater:dbt", "sqlfluff:templater:python"];

const SQL_PROVIDERS: &str = include_str!("../../../../../sql/private/providers.bzl");

fn parse_dialect_table(text: &str) -> Option<Vec<(&str, &str)>> {
    let (_, rest) = text.split_once("\nSQLFLUFF_DIALECTS = {\n")?;
    let (body, _) = rest.split_once("\n}")?;
    body.lines()
        .map(|line| {
            let (key, value) = line.trim().strip_suffix(',')?.split_once(':')?;
            Some((quoted(key)?, quoted(value)?))
        })
        .collect()
}

fn quoted(part: &str) -> Option<&str> {
    part.trim().strip_prefix('"')?.strip_suffix('"')
}

fn sql_library_dialects() -> &'static [(&'static str, &'static str)] {
    static TABLE: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    TABLE.get_or_init(|| parse_dialect_table(SQL_PROVIDERS).unwrap_or_default())
}

pub fn dialect_from_sql_library(name: &str) -> Result<&'static str, String> {
    sql_library_dialects()
        .iter()
        .find(|(library, _)| *library == name)
        .map(|(_, sqlfluff)| *sqlfluff)
        .ok_or_else(|| {
            format!(
                "sqlfluff has no `{name}` dialect; use another dialect or tag the target no-lint"
            )
        })
}

#[must_use]
pub fn suffix_dialect(basename: &str) -> Option<&str> {
    let mut parts = basename.rsplit('.');
    if parts.next()? != "sql" {
        return None;
    }
    let suffix = parts.next()?;
    let _unused = parts.next()?;
    dialect_from_sql_library(suffix).is_ok().then_some(suffix)
}

fn config_dialect(value: &str) -> Result<Option<&'static str>, String> {
    if value.is_empty() || value.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    DIALECTS
        .iter()
        .find(|known| **known == value)
        .map(|known| Some(*known))
        .ok_or_else(|| {
            format!(
                "sqlfluff has no `{value}` dialect; use one of {}",
                DIALECTS.join(", ")
            )
        })
}

pub fn check_config(text: &str) -> Result<Option<&'static str>, String> {
    let body = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n");
    let mut section = String::new();
    let mut templater: Option<String> = None;
    let mut dialect = None;
    let mut in_key = false;
    let mut indent_level = 0usize;
    for (index, raw) in body.split(CONFIG_LINE_BREAKS).enumerate() {
        let number = index + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if in_key && indent > indent_level {
            continue;
        }
        indent_level = indent;
        if let Some(rest) = line.strip_prefix('[') {
            let Some(name) = rest.strip_suffix(']') else {
                return Err(format!(
                    "sqlfluff config line {number}: unterminated section"
                ));
            };
            section = name.trim().to_ascii_lowercase();
            in_key = false;
            if BANNED_SECTIONS.contains(&section.as_str()) {
                return Err(format!(
                    "sqlfluff config line {number}: [{section}] is not allowed: dx runs only the {} templaters",
                    TEMPLATERS.join(", ")
                ));
            }
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once(['=', ':']) else {
            return Err(format!(
                "sqlfluff config line {number}: expected `key = value`"
            ));
        };
        in_key = true;
        let key = raw_key.trim().to_ascii_lowercase();
        let value = raw_value.trim();
        if BANNED_KEYS.contains(&key.as_str()) {
            return Err(format!(
                "sqlfluff config line {number}: `{key}` is not allowed: dx does not load macros or libraries from the file system"
            ));
        }
        if section == "sqlfluff" {
            match key.as_str() {
                "dialect" => {
                    dialect = config_dialect(value)
                        .map_err(|err| format!("sqlfluff config line {number}: {err}"))?;
                }
                "templater" => templater = Some(value.to_ascii_lowercase()),
                _ => {}
            }
        }
    }
    if let Some(name) = templater.as_deref()
        && !TEMPLATERS.contains(&name)
    {
        return Err(format!(
            "sqlfluff config templater `{name}` is not allowed: dx accepts only {}",
            TEMPLATERS.join(", ")
        ));
    }
    Ok(dialect)
}

fn sql_text(sql: &[u8]) -> Cow<'_, str> {
    str::from_utf8(sql).map_or_else(
        |_not_utf8| {
            sql.iter()
                .filter(|byte| !matches!(**byte, 0 | 0xfe | 0xff))
                .map(|byte| char::from(*byte))
                .collect()
        },
        Cow::Borrowed,
    )
}

pub fn check_inline_config(sql: &[u8]) -> Result<(), String> {
    let text = sql_text(sql);
    let body = text
        .strip_prefix('\u{feff}')
        .unwrap_or(&text)
        .replace("\r\n", "\n");
    for (index, raw) in body.split(PYTHON_LINE_BREAKS).enumerate() {
        let mut line = raw.trim_start();
        let Some(rest) = ["--", "#", "/*"]
            .iter()
            .find_map(|marker| line.strip_prefix(marker))
        else {
            continue;
        };
        line = rest.trim_start().trim_start_matches('-').trim_start();
        let lower = line.to_ascii_lowercase();
        if !lower.starts_with("sqlfluff") {
            continue;
        }
        if let Some(key) = BANNED_KEYS.iter().find(|key| lower.contains(*key)) {
            return Err(format!(
                "inline sqlfluff directive on line {}: `{key}` is not allowed: dx does not load macros or libraries from the file system",
                index + 1
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_config_without_a_dialect_passes() {
        assert_eq!(check_config(""), Ok(None));
        assert_eq!(
            check_config("\u{feff}[sqlfluff]\r\ntemplater = raw\r\n"),
            Ok(None)
        );
        assert_eq!(
            check_config(
                "# c\n[sqlfluff]\ntemplater = jinja\nexclude_rules =\n    LT01,\n    LT02\n[sqlfluff:rules:capitalisation.keywords]\ncapitalisation_policy = lower\n"
            ),
            Ok(None)
        );
        assert_eq!(check_config("[sqlfluff:core]\n"), Ok(None));
    }

    #[test]
    fn a_config_names_a_dialect_that_sqlfluff_has() {
        for (text, want) in [
            ("", None),
            ("[sqlfluff]\ntemplater = raw\n", None),
            ("[sqlfluff]\ndialect = \n", None),
            ("[sqlfluff]\ndialect = None\n", None),
            ("[sqlfluff:rules]\ndialect = duckdb\n", None),
            ("\u{feff}[sqlfluff]\r\ndialect = duckdb\r\n", Some("duckdb")),
        ] {
            assert_eq!(check_config(text), Ok(want), "{text}");
        }
        let err = check_config("[sqlfluff]\ndialect = postgresql\n").unwrap_err();
        assert!(
            err.contains("line 2: sqlfluff has no `postgresql` dialect; use one of ansi, athena"),
            "{err}"
        );
    }

    #[test]
    fn sql_library_dialects_map_to_sqlfluff_names() {
        for (name, want) in [
            ("postgresql", "postgres"),
            ("spark", "sparksql"),
            ("transactsql", "tsql"),
            ("plsql", "oracle"),
            ("mysql", "mysql"),
        ] {
            assert_eq!(dialect_from_sql_library(name), Ok(want));
        }
        for name in ["n1ql", "singlestoredb", "db2i"] {
            let err = dialect_from_sql_library(name).expect_err(name);
            assert!(err.contains(name), "{err}");
        }
        for name in [
            "bigquery",
            "clickhouse",
            "db2",
            "hive",
            "mariadb",
            "redshift",
        ] {
            assert!(DIALECTS.contains(&dialect_from_sql_library(name).unwrap()));
        }
    }

    #[test]
    fn the_sql_library_table_is_read_from_the_sql_providers() {
        let table = parse_dialect_table(SQL_PROVIDERS).expect("SQLFLUFF_DIALECTS parses");
        assert_ne!(table, Vec::new());
        assert_eq!(sql_library_dialects(), table.as_slice());
        for (index, (library, sqlfluff)) in table.iter().enumerate() {
            assert!(
                DIALECTS.contains(sqlfluff),
                "{library} maps to unknown {sqlfluff}"
            );
            assert!(
                table
                    .iter()
                    .skip(index + 1)
                    .all(|(other, _)| other != library),
                "{library} is listed twice"
            );
        }
    }

    #[test]
    fn a_dialect_table_line_that_is_not_a_pair_is_refused() {
        let text = |body: &str| format!("x = 1\nSQLFLUFF_DIALECTS = {{\n{body}\n}}\n");
        assert_eq!(
            parse_dialect_table(&text("    \"spark\": \"sparksql\",")),
            Some(vec![("spark", "sparksql")])
        );
        assert_eq!(parse_dialect_table(&text("    # spark")), None);
        assert_eq!(parse_dialect_table(&text("    \"spark\": SPARK,")), None);
        assert_eq!(parse_dialect_table("SQL = {}\n"), None);
    }

    #[test]
    fn the_dialect_suffix_is_read_from_the_file_name() {
        assert_eq!(suffix_dialect("a.postgresql.sql"), Some("postgresql"));
        assert_eq!(suffix_dialect("a.sql"), None);
        assert_eq!(suffix_dialect("postgresql.sql"), None);
        assert_eq!(suffix_dialect("a.n1ql.sql"), None);
        assert_eq!(suffix_dialect("a.postgresql.txt"), None);
    }

    #[test]
    fn project_code_templaters_and_file_system_loaders_are_refused() {
        for templater in ["dbt", "python", "other"] {
            let text = format!("[sqlfluff]\ntemplater = {templater}\n");
            assert!(check_config(&text).is_err(), "{templater}");
        }
        for section in ["sqlfluff:templater:dbt", "sqlfluff:templater:python"] {
            let text = format!("[sqlfluff]\n[{section}]\nproject_dir = .\n");
            assert!(check_config(&text).is_err(), "{section}");
        }
        for key in [
            "library_path",
            "load_macros_from_path",
            "loader_search_path",
        ] {
            let text = format!("[sqlfluff]\n[sqlfluff:templater:jinja]\n{key} = macros\n");
            let err = check_config(&text).expect_err(key);
            assert!(err.contains(key), "{err}");
        }
    }

    #[test]
    fn indented_lines_without_a_key_above_are_keys() {
        let err = check_config("[sqlfluff]\n[sqlfluff:templater:jinja]\n  library_path = /x\n")
            .expect_err("library_path");
        assert!(err.contains("library_path"), "{err}");
        let templater_err =
            check_config("[sqlfluff]\n  templater = python\n").expect_err("templater");
        assert!(templater_err.contains("python"), "{templater_err}");
        let sibling_err = check_config("[sqlfluff]\n  exclude_rules = x\n  templater = python\n")
            .expect_err("templater");
        assert!(sibling_err.contains("python"), "{sibling_err}");
        assert_eq!(
            check_config("[sqlfluff]\nexclude_rules =\n  library_path = x\n"),
            Ok(None)
        );
    }

    #[test]
    fn inline_directives_with_banned_keys_are_refused() {
        for line in [
            "-- sqlfluff:templater:jinja:library_path:/d",
            "--sqlfluff:library_path:/d",
            "  -- SQLFLUFF:templater:jinja:load_macros_from_path:m",
            "-- sqlfluff:loader_search_path:x",
        ] {
            let sql = format!("select 1\n{line}\n");
            assert!(check_inline_config(sql.as_bytes()).is_err(), "{line}");
        }
        check_inline_config(b"-- sqlfluff:disable:LT01\nselect 1 -- library_path\n").unwrap();
        check_inline_config(b"-- library_path is a name\n").unwrap();
    }

    #[test]
    fn inline_directives_are_found_after_every_python_line_break() {
        let directive = "-- sqlfluff:templater:jinja:library_path:/d";
        for (before, number) in [
            ("", 1),
            ("\u{feff}", 1),
            ("select 1\n", 2),
            ("select 1\r", 2),
            ("select 1\r\n", 2),
            ("select 1\n\r", 3),
            ("select 1\u{b}", 2),
            ("select 1\u{c}", 2),
            ("select 1\u{1c}", 2),
            ("select 1\u{1d}", 2),
            ("select 1\u{1e}", 2),
            ("select 1\u{85}", 2),
            ("select 1\u{2028}", 2),
            ("select 1\u{2029}", 2),
        ] {
            let err =
                check_inline_config(format!("{before}{directive}\n").as_bytes()).expect_err(before);
            assert!(
                err.contains(&format!("on line {number}: `library_path`")),
                "{before:?}: {err}"
            );
        }
        check_inline_config(format!("select 1\u{1f}{directive}\n").as_bytes()).unwrap();
    }

    #[test]
    fn inline_directives_are_found_in_every_encoding_sqlfluff_detects() {
        let utf16 = |text: &str, bytes: fn(u16) -> [u8; 2]| -> Vec<u8> {
            text.encode_utf16().flat_map(bytes).collect()
        };
        let utf32 = |text: &str, bytes: fn(u32) -> [u8; 4]| -> Vec<u8> {
            text.chars()
                .flat_map(|letter| bytes(u32::from(letter)))
                .collect()
        };
        let encoded = |text: &str| {
            [
                (
                    "latin-1",
                    [b"-- gr\xf6\xdfe\n".as_slice(), text.as_bytes()].concat(),
                ),
                (
                    "shift_jis",
                    [b"-- \x93\xfa\x96\x7b\n".as_slice(), text.as_bytes()].concat(),
                ),
                (
                    "utf-16-le",
                    utf16(&format!("\u{feff}{text}"), u16::to_le_bytes),
                ),
                (
                    "utf-16-be",
                    utf16(&format!("\u{feff}{text}"), u16::to_be_bytes),
                ),
                (
                    "utf-16-le without a byte order mark",
                    utf16(&format!("-- gr\u{f6}\u{df}e\n{text}"), u16::to_le_bytes),
                ),
                (
                    "utf-32-le",
                    utf32(&format!("\u{feff}{text}"), u32::to_le_bytes),
                ),
            ]
        };
        for (encoding, sql) in encoded("-- sqlfluff:templater:jinja:library_path:/d\n") {
            let err = check_inline_config(&sql).expect_err(encoding);
            assert!(err.contains("`library_path`"), "{encoding}: {err}");
        }
        for (encoding, sql) in encoded("-- sqlfluff:disable:LT01\nselect 1 -- library_path\n") {
            assert_eq!(check_inline_config(&sql), Ok(()), "{encoding}");
        }
    }

    #[test]
    fn config_lines_end_where_python_reads_a_line_of_a_file() {
        for line_break in ["\n", "\r", "\r\n"] {
            let err = check_config(&format!(
                "[sqlfluff]{line_break}# c{line_break}library_path = x{line_break}"
            ))
            .expect_err(line_break);
            assert!(err.contains("line 3: `library_path`"), "{err}");
        }
        for text in ["\u{b}", "\u{c}", "\u{85}", "\u{2028}"] {
            assert_eq!(
                check_config(&format!("[sqlfluff]\n# c{text}library_path = x\n")),
                Ok(None)
            );
        }
    }

    #[test]
    fn malformed_lines_are_refused() {
        for (text, want) in [
            ("[sqlfluff\n", "line 1: unterminated section"),
            (
                "[sqlfluff]\ndialect ansi\n",
                "line 2: expected `key = value`",
            ),
        ] {
            let err = check_config(text).expect_err(text);
            assert!(err.contains(want), "{err}");
        }
    }
}
