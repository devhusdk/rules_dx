use anyhow::ensure;

pub fn widest() -> anyhow::Result<u32> {
    ensure!(wide::WIDTH > slim::WIDTH, "narrow is wider than wide");
    Ok(wide::WIDTH)
}

#[must_use]
pub fn widest_outside() -> Option<u32> {
    outer::widest(&[slim::WIDTH, wide::WIDTH])
}

#[must_use]
pub const fn total() -> u32 {
    shop_tally::TALLY + added::SUM
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_path_dependencies_resolve() {
        assert_eq!(widest().expect("widths"), wide::WIDTH);
    }

    #[test]
    fn a_path_dependency_in_a_folder_of_another_name_resolves() {
        assert_eq!(total(), 2);
    }

    #[test]
    fn a_path_dependency_of_a_path_dependency_resolves() {
        assert_eq!(widest_outside(), Some(wide::WIDTH));
    }
}
