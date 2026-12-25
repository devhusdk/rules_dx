use dx_path::state::SCHEMA_DIR;

#[derive(Debug, Clone, Copy)]
pub struct ConfigSchema {
    pub config: &'static str,
    pub name: &'static str,
    pub text: &'static str,
}

pub static SECURITY: ConfigSchema = ConfigSchema {
    config: "security.toml",
    name: "security.schema.json",
    text: include_str!("../security.schema.json"),
};

pub static LICENSE: ConfigSchema = ConfigSchema {
    config: "license.toml",
    name: "license.schema.json",
    text: include_str!("../license.schema.json"),
};

pub static ALL: [&ConfigSchema; 2] = [&SECURITY, &LICENSE];

impl ConfigSchema {
    #[inline]
    #[must_use]
    pub fn path(&self) -> String {
        format!("{SCHEMA_DIR}/{}", self.name)
    }

    #[inline]
    #[must_use]
    pub fn directive(&self) -> String {
        format!("#:schema ./{}", self.path())
    }

    #[inline]
    #[must_use]
    pub fn named_in(&self, text: &str) -> bool {
        text.lines()
            .filter_map(|line| line.trim().strip_prefix("#:schema"))
            .any(|named| {
                let named = named.trim();
                named.strip_prefix("./").unwrap_or(named) == self.path()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{ALL, SECURITY};

    #[test]
    fn a_config_names_its_schema_by_the_local_path() {
        for schema in ALL {
            assert!(schema.named_in(&format!("# mine\n\n{}\n", schema.directive())));
        }
        for (text, named) in [
            ("#:schema .dx/schema/security.schema.json\r\n", true),
            ("#:schema ./.dx/schema/license.schema.json\n", false),
            ("#:schema ./cli/audit/schema/security.schema.json\n", false),
            ("# .dx/schema/security.schema.json\n", false),
            ("", false),
        ] {
            assert_eq!(SECURITY.named_in(text), named, "{text:?}");
        }
    }
}
