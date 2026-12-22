use serde_json::Value;

#[inline]
pub fn resource_list(template: &[u8]) -> serde_json::Result<Vec<u8>> {
    let mut document: Value = serde_json::from_slice(template)?;
    if let Some(resources) = document.get_mut("resources")
        && let Some(symbolic) = resources.as_object()
    {
        *resources = symbolic
            .values()
            .filter(|resource| resource.get("existing") != Some(&Value::Bool(true)))
            .cloned()
            .collect();
    }
    serde_json::to_vec_pretty(&document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn symbolic_resources_become_an_indented_list_of_those_the_template_deploys() {
        let storage = json!({"type": "Microsoft.Storage/storageAccounts", "name": "a"});
        let module = json!({"type": "Microsoft.Resources/deployments"});
        let known = json!({"existing": true, "type": "Microsoft.KeyVault/vaults", "name": "b"});
        for (resources, listed) in [
            (
                json!({"account": storage, "known": known, "sized": module}),
                json!([storage, module]),
            ),
            (json!({"known": known}), json!([])),
            (json!([module, storage]), json!([module, storage])),
        ] {
            let template = |of: &Value| json!({"contentVersion": "1.0.0.0", "resources": of});
            let written = resource_list(template(&resources).to_string().as_bytes()).expect("JSON");
            let indented = format!("{:#}", template(&listed));
            assert_eq!(String::from_utf8_lossy(&written), indented, "{resources}");
        }
        let _malformed = resource_list(b"{").expect_err("a cut template");
    }
}
