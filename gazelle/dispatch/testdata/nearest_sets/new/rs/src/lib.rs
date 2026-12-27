#[must_use]
pub fn show(value: u32) -> String {
    itoa::Buffer::new().format(value).to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn shows() {
        assert_eq!(super::show(3), "3");
    }
}
