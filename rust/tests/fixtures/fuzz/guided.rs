#[must_use]
pub fn parse(data: &[u8]) -> usize {
    for (index, want) in b"dxrs".iter().enumerate() {
        if data.get(index) != Some(want) {
            return data.len();
        }
    }
    panic!("planted crash");
}
