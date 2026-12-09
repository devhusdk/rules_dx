//! A root-package `rust_test` the e2e consumer builds and runs.

#[cfg(test)]
mod tests {
    #[test]
    fn hello() {
        assert_eq!("hello".len(), 5);
    }
}
