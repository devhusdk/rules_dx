#[cfg(test)]
mod test {
    pub(super) const fn helper() -> u32 {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use test::helper;

    #[test]
    fn helps() {
        assert_eq!(helper(), 1);
    }
}
