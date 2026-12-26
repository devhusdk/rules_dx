use quick_xml::Reader;

pub fn text(value: &str) -> String {
    serde_json::to_string(value).unwrap()
}

pub fn read(text: &str) -> Reader<&[u8]> {
    Reader::from_str(text)
}
