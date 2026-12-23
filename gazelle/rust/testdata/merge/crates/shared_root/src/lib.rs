pub fn answer() -> u32 {
    42
}

#[cfg(test)]
mod tests {
    #[test]
    fn works() {
        assert_eq!(super::answer(), 42);
    }
}
