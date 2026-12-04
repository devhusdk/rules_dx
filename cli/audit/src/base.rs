pub(crate) fn base_text(file: &str) -> Option<&'static str> {
    match file {
        "licenses" => Some(include_str!("../base/licenses.toml")),
        "security" => Some(include_str!("../base/security.toml")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_base_parses_and_has_no_entries() {
        let base = base_text("security").expect("security base");
        let security = crate::exception::load_security(Some(base)).expect("parses");
        assert!(security.exceptions.is_empty() && security.uncovered.is_empty());
        let base = base_text("licenses").expect("licenses base");
        let licenses = crate::license_policy::load_licenses(Some(base)).expect("parses");
        assert!(licenses.exceptions.is_empty() && licenses.inventory.is_empty());
    }
}
