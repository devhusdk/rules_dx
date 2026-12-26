use super::*;

#[test]
fn render_json_escapes_control_and_markup() {
    let value = serde_json::json!({"k": "a\"b\\c\nd\u{1}<&>"});
    let text = render_json(&value).expect("renders");
    assert_eq!(text, "{\n  \"k\": \"a\\\"b\\\\c\\nd\\u0001<&>\"\n}\n");
    assert_eq!(serde_json::from_str::<Value>(&text).expect("parses"), value);
}

#[test]
fn write_replaces_an_existing_file_whole() {
    let dir = dx_test_scratch::tempdir("dx-atomic-fs-");
    let path = dir.path().join("doc.json");
    let long = serde_json::json!({"items": ["alpha", "beta", "gamma", "delta"]});
    write_json(&path, &long).expect("writes long");
    let short = serde_json::json!({"a": 1});
    write_json(&path, &short).expect("writes short");
    assert_eq!(
        std::fs::read_to_string(&path).expect("reads"),
        render_json(&short).expect("renders")
    );
    let names = std::fs::read_dir(dir.path())
        .expect("lists")
        .map(|entry| entry.expect("entry").file_name())
        .collect::<Vec<_>>();
    assert_eq!(names, vec![std::ffi::OsString::from("doc.json")]);
}

#[test]
fn files_round_trip_and_report_their_path() {
    let dir = dx_test_scratch::tempdir("dx-atomic-fs-");
    let path = dir.path().join("doc.json");
    let value = serde_json::json!({"a": [1, 2], "b": "x"});
    write_json(&path, &value).expect("writes");
    assert_eq!(
        std::fs::read_to_string(&path).expect("reads"),
        "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": \"x\"\n}\n"
    );
    let (bytes, back): (Vec<u8>, Value) = read_json_bytes(&path).expect("reads json");
    assert_eq!(back, value);
    assert_eq!(bytes, std::fs::read(&path).expect("reads bytes"));

    let missing = read_json::<Value>(&dir.path().join("missing.json")).expect_err("missing file");
    assert!(matches!(missing, JsonError::Io(PathIoError::Read { .. })));

    std::fs::write(&path, "{").expect("writes bad json");
    let bad = read_json::<Value>(&path).expect_err("bad json");
    assert!(
        bad.to_string()
            .starts_with(&format!("{} is not valid JSON", path.display()))
    );
}

#[test]
fn render_formatted_keeps_a_list_on_one_line_while_it_fits() {
    let fits = "x".repeat(65);
    let long = "x".repeat(66);
    let value = serde_json::json!({
        "deep": {"empty": [], "none": {}, "rows": [{"a": 1}, ["b", null]]},
        "fits": [fits],
        "long": [long],
        "text": "a\"b",
        "zero": [format!("{fits}x")],
    });
    assert_eq!(
        render_formatted(&value),
        format!(
            concat!(
                "{{\n",
                "\t\"deep\": {{\n",
                "\t\t\"empty\": [],\n",
                "\t\t\"none\": {{}},\n",
                "\t\t\"rows\": [\n",
                "\t\t\t{{\n",
                "\t\t\t\t\"a\": 1\n",
                "\t\t\t}},\n",
                "\t\t\t[\"b\", null]\n",
                "\t\t]\n",
                "\t}},\n",
                "\t\"fits\": [\"{fits}\"],\n",
                "\t\"long\": [\n",
                "\t\t\"{long}\"\n",
                "\t],\n",
                "\t\"text\": \"a\\\"b\",\n",
                "\t\"zero\": [\"{fits}x\"]\n",
                "}}\n",
            ),
            fits = fits,
            long = long,
        )
    );
}
