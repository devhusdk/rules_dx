use anyhow::ensure;

pub fn widest() -> anyhow::Result<u32> {
    ensure!(wide::WIDTH > slim::WIDTH, "narrow is wider than wide");
    Ok(wide::WIDTH)
}

#[must_use]
pub fn widest_outside() -> Option<u32> {
    outer::widest(&[slim::WIDTH, wide::WIDTH])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_path_dependencies_resolve() {
        assert_eq!(widest().expect("widths"), wide::WIDTH);
    }

    #[test]
    fn a_path_dependency_of_a_path_dependency_resolves() {
        assert_eq!(widest_outside(), Some(wide::WIDTH));
    }
}
