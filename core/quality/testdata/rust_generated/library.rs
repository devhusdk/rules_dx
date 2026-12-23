pub const DATA: &str = include_str!("data.txt");

pub fn nothing(text: &str) -> usize {
    text.len() * 0
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_is_zero() {
        let zero = super::DATA.len() * 0;
        assert_eq!(super::nothing(super::DATA), zero);
        let unused = 1;
    }
}
