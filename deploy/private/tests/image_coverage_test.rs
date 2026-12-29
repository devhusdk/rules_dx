#[cfg(test)]
mod tests {
    use dx_testing::{env_rootpaths, env_text};
    use prost::Message as _;
    use serde_json::{Map, Value};
    use stardoc_output_proto::stardoc_output::ModuleInfo;
    use std::collections::BTreeSet;
    use std::fs;

    fn table(variable: &str) -> Map<String, Value> {
        serde_json::from_str(&env_text(variable)).expect("a JSON object")
    }

    fn public_binary_rules() -> BTreeSet<String> {
        env_rootpaths("DX_STARLARK_DOCS")
            .into_iter()
            .flat_map(|doc| {
                let bytes = fs::read(doc.resolve()).expect("a doc file");
                let module = ModuleInfo::decode(bytes.as_slice()).expect("a ModuleInfo");
                let rules = module.rule_info.into_iter().map(|rule| rule.rule_name);
                let macros = module.macro_info.into_iter().map(|item| item.macro_name);
                let functions = module.func_info.into_iter().map(|item| item.function_name);
                rules.chain(macros).chain(functions).collect::<Vec<_>>()
            })
            .filter(|name| name.ends_with("_binary") && !name.contains('.'))
            .collect()
    }

    #[test]
    fn every_public_binary_rule_has_a_demo_image_or_a_reason_for_none() {
        let images = table("DX_BINARY_RULE_IMAGES");
        let without = table("DX_BINARY_RULES_WITHOUT_IMAGE");
        let both: Vec<&String> = images
            .keys()
            .filter(|rule| without.contains_key(*rule))
            .collect();
        assert_eq!(both, Vec::<&String>::new(), "listed twice");
        let listed: BTreeSet<String> = images.keys().chain(without.keys()).cloned().collect();
        assert_eq!(
            listed,
            public_binary_rules(),
            "list each public binary rule in deploy/private/image_demo/demos.bzl, \
             with a demo image or the reason it cannot have one"
        );
    }
}
