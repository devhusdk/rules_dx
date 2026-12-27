use super::{Value, decoded, names_dependencies, parse};

fn shown(value: &Value) -> String {
    match value {
        Value::List(items) => {
            let items: Vec<String> = items
                .iter()
                .map(|item| format!("{}:{}", item.line, shown(&item.value)))
                .collect();
            format!("({})", items.join(" "))
        }
        Value::Null => "null".to_owned(),
        Value::Table(table) => {
            let entries: Vec<String> = table
                .0
                .iter()
                .map(|entry| format!("{}:{}={}", entry.line, entry.name, shown(&entry.value)))
                .collect();
            format!("{{{}}}", entries.join(" "))
        }
        Value::Text(text) => format!("{text:?}"),
        Value::Word(word) => word.clone(),
    }
}

#[test]
fn only_a_list_or_a_manifest_with_required_modules_names_dependencies() {
    for (path, text, want) in [
        ("a/Requirements.psd1", "@{}", true),
        ("build.depend.psd1", "@{}", true),
        ("Greet.psd1", "@{ RootModule = 'Greet.psm1' }", false),
        ("Greet.psd1", "@{ RequiredModules = @() }", false),
        ("Greet.psd1", "@{ requiredmodules = 'Pester' }", true),
        ("Greet.psd1", "@{ RequiredModules = @('Pester'", true),
        ("Greet.psd1", "Write-Output 1", false),
    ] {
        assert_eq!(
            names_dependencies(path, text.as_bytes()),
            want,
            "{path}: {text}"
        );
    }
}

#[test]
fn a_data_file_reads_as_a_table() {
    for (text, want) in [
        ("@{}", "{}"),
        (
            "\u{feff}# head\r\n<# a\n= #>\n@{\r\n  A = '1.0' # why\r\n  'b c' = \"x`\"\"; D = $null\n}\n",
            "{5:A=\"1.0\" 6:b c=\"x\\\"\" 6:D=null}",
        ),
        (
            "@{\n  A = 'x',\n    'y'\n  B = @(\n    'm'\n    @{ N = 1.2 }, 'o'\n  )\n  C = @('z')\n}",
            "{2:A=(2:\"x\" 3:\"y\") 4:B=(5:\"m\" 6:{6:N=1.2} 6:\"o\") 8:C=(8:\"z\")}",
        ),
        (
            "@{ A = 'it''s'\nB = @'\none\n'two' = 'x'\n'@\nC = $true }",
            "{1:A=\"it's\" 2:B=\"one\\n'two' = 'x'\" 6:C=$true}",
        ),
        (
            "@{ psake::x = 'latest'; 'a/b' = @{} }",
            "{1:psake::x=\"latest\" 1:a/b={}}",
        ),
    ] {
        assert_eq!(shown(&Value::Table(parse(text).unwrap())), want, "{text}");
    }
}

#[test]
fn names_match_in_any_case_and_one_value_is_a_list_of_one() {
    let table = parse("@{ RequiredModules = 'A'; Empty = $null }").unwrap();
    assert_eq!(table.text("requiredmodules"), Some("A"));
    let entry = table.get("REQUIREDMODULES").unwrap();
    assert_eq!(entry.items(), [(1, &Value::Text("A".to_owned()))]);
    assert_eq!(table.get("empty").unwrap().items().first(), None);
    assert_eq!(table.text("Empty"), None);
}

#[test]
fn the_encodings_that_powershell_writes_are_read() {
    let units: Vec<u16> = "\u{feff}@{ A = 'é' }".encode_utf16().collect();
    let little: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    let big: Vec<u8> = units.iter().flat_map(|unit| unit.to_be_bytes()).collect();
    for bytes in [little, big, "@{ A = 'é' }".as_bytes().to_vec()] {
        let table = parse(&decoded(&bytes)).unwrap();
        assert_eq!(table.text("A"), Some("é"));
    }
    assert_eq!(decoded(b"# \xe9"), "# \u{fffd}");
}

#[test]
fn a_broken_file_fails_with_its_line() {
    let deep = format!("@{{ A = {}", "@(".repeat(80));
    for (text, want) in [
        ("", "line 1: the file is not one @{ } table"),
        ("A = 1", "line 1: the file is not one @{ } table"),
        ("@{\nA = 1", "line 2: an entry has more than one value"),
        ("@{\nA = 1\n", "line 3: a table has no end"),
        ("@{\nA\n}", "line 2: an entry has no value"),
        ("@{\nA = }", "line 2: a value is missing"),
        ("@{\n= 1 }", "line 2: an entry has no name"),
        ("@{ A = 1 2 }", "line 1: an entry has more than one value"),
        ("@{ A = @(1 2) }", "line 1: a list has no end"),
        ("@{ A = 'x\n", "line 1: a string has no end"),
        ("@{ A = @'\nx\n", "line 1: a string has no end"),
        ("<# x", "line 1: a comment has no end"),
        ("@{ A = @x }", "line 1: a @ starts no table, list or string"),
        ("@{ A = ` 1 }", "line 1: a ` is not at the end of the line"),
        ("@{ A = [int]1 }", "line 1: [ is not part of a data file"),
        ("@{} x", "line 1: something follows the table"),
        (deep.as_str(), "line 1: values are nested too deeply"),
    ] {
        assert_eq!(parse(text).unwrap_err().to_string(), want, "{text}");
    }
}
