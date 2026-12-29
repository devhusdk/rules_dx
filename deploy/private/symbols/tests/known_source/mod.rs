pub(crate) fn assert_line_in_known_function(line: usize) {
    let source = String::from_utf8(dx_testing::read_bytes(&dx_testing::env_file(
        "DX_KNOWN_SOURCE",
    )))
    .unwrap();
    let source_lines: Vec<&str> = source.lines().collect();
    let start = source_lines
        .iter()
        .position(|text| text.contains("dx_known_function(int value)"))
        .expect("dx_known_function in known.c");
    let end = source_lines
        .iter()
        .skip(start)
        .position(|text| *text == "}")
        .expect("end of dx_known_function")
        .saturating_add(start);
    assert!(
        (start..=end).contains(&(line - 1)),
        "line {line} is {:?}, outside dx_known_function",
        source_lines.get(line - 1)
    );
}
