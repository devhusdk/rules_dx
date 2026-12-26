use anyhow::ensure;

pub fn widest() -> anyhow::Result<u32> {
    ensure!(wide::WIDTH > slim::WIDTH, "narrow is wider than wide");
    Ok(wide::WIDTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_path_dependencies_resolve() {
        assert_eq!(widest().expect("widths"), wide::WIDTH);
    }
}
