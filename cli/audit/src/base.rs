pub(in crate) fn base_text(file: &str) -> Option<&'static str> {
    match file {
        "licenses" => Some(include_str!("../base/licenses.toml")),
        "security" => Some(include_str!("../base/security.toml")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exception;
    use crate::license_policy;

    #[test]
    fn every_base_parses_and_has_no_entries() {
        let base = base_text("security").expect("security base");
        let security = exception::load_security(Some(base)).expect("parses");
        assert!(security.exceptions.is_empty() && security.uncovered.is_empty());
        let base_2 = base_text("licenses").expect("licenses base");
        let licenses = license_policy::load_licenses(Some(base_2)).expect("parses");
        assert!(licenses.exceptions.is_empty() && licenses.inventory.is_empty());
    }
}
