use super::{
    Invocation, KubeconformConfig, KubeconformConfigFile, OsString, Path, PathBuf, assemble,
};

pub const KUBECONFORM_CONFIG_SUFFIX: &str = ".kubeconform.json";

const KUBECONFORM_CORE_TEMPLATE: &str = "{{.ResourceKind}}{{.KindSuffix}}.json";

const KUBECONFORM_CRD_TEMPLATE: &str = "{{.Group}}/{{.ResourceKind}}_{{.ResourceAPIVersion}}.json";

fn remote_location(location: &str) -> bool {
    location == "default" || location.contains("://")
}

fn schema_dir(base: &Path, key: &str, rel: &str) -> Result<PathBuf, String> {
    if remote_location(rel) {
        return Err(format!(
            "kubeconform {key} must be a local directory, got {rel:?}"
        ));
    }
    if !dx_path_core::plain_relative(rel) {
        return Err(format!(
            "kubeconform {key} must be a relative forward-slash path below the config, got {rel:?}"
        ));
    }
    Ok(rel
        .split('/')
        .fold(base.to_path_buf(), |dir, part| dir.join(part)))
}

pub fn kubeconform_config(config: &Path, bytes: &[u8]) -> Result<KubeconformConfig, String> {
    let name = config
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if !name.ends_with(KUBECONFORM_CONFIG_SUFFIX) {
        return Err(format!(
            "kubeconform config {} must end with {KUBECONFORM_CONFIG_SUFFIX}",
            config.display()
        ));
    }
    let raw: KubeconformConfigFile = serde_json::from_slice(bytes)
        .map_err(|err| format!("kubeconform config {}: {err}", config.display()))?;
    let version = &raw.kubernetes_version;
    if version.is_empty()
        || !version
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-'))
    {
        return Err(format!(
            "kubeconform kubernetes_version is not a version: {version:?}"
        ));
    }
    for kind in &raw.skip_kinds {
        if kind.is_empty() || kind.contains(',') || kind.chars().any(char::is_whitespace) {
            return Err(format!(
                "kubeconform skip_kinds entry is not a kind: {kind:?}"
            ));
        }
    }
    let base = config.parent().unwrap_or_else(|| Path::new(""));
    Ok(KubeconformConfig {
        core_dir: schema_dir(base, "core_dir", &raw.core_dir)?,
        crd_dir: schema_dir(base, "crd_dir", &raw.crd_dir)?,
        kubernetes_version: raw.kubernetes_version,
        skip_kinds: raw.skip_kinds,
    })
}

fn schema_location(dir: &Path, template: &str) -> Result<String, String> {
    let dir = dir
        .to_str()
        .ok_or_else(|| format!("kubeconform schema dir is not UTF-8: {}", dir.display()))?;
    let location = format!("{}/{template}", dir.trim_end_matches(['/', '\\']));
    if dir.is_empty() || remote_location(dir) {
        return Err(format!(
            "kubeconform schema location must be local, got {location:?}"
        ));
    }
    Ok(location)
}

pub fn kubeconform_check(
    binary: &Path,
    config: &KubeconformConfig,
    files: &[&Path],
) -> Result<Invocation, String> {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("-output"),
        OsString::from("json"),
        OsString::from("-summary=false"),
        OsString::from("-kubernetes-version"),
        OsString::from(&config.kubernetes_version),
        OsString::from("-strict"),
    ];
    if !config.skip_kinds.is_empty() {
        head.push(OsString::from("-skip"));
        head.push(OsString::from(config.skip_kinds.join(",")));
    }
    for (dir, template) in [
        (&config.core_dir, KUBECONFORM_CORE_TEMPLATE),
        (&config.crd_dir, KUBECONFORM_CRD_TEMPLATE),
    ] {
        head.push(OsString::from("-schema-location"));
        head.push(OsString::from(schema_location(dir, template)?));
    }
    Ok(assemble(binary, head, files, ""))
}

#[must_use]
pub fn helm_lint(
    binary: &Path,
    chart_dir: &Path,
    values: &[&Path],
    kube_version: Option<&str>,
) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("lint"),
        chart_dir.as_os_str().to_owned(),
        OsString::from("--quiet"),
    ];
    helm_inputs(&mut head, values, kube_version);
    assemble(binary, head, &[], "")
}

#[must_use]
pub fn helm_template(
    binary: &Path,
    release: &str,
    namespace: &str,
    chart_dir: &Path,
    values: &[&Path],
    kube_version: Option<&str>,
) -> Invocation {
    let mut head = vec![
        binary.as_os_str().to_owned(),
        OsString::from("template"),
        OsString::from(release),
        chart_dir.as_os_str().to_owned(),
        OsString::from("--namespace"),
        OsString::from(namespace),
    ];
    helm_inputs(&mut head, values, kube_version);
    assemble(binary, head, &[], "")
}

fn helm_inputs(head: &mut Vec<OsString>, values: &[&Path], kube_version: Option<&str>) {
    if let Some(version) = kube_version {
        head.push(OsString::from("--kube-version"));
        head.push(OsString::from(version));
    }
    for path in values {
        head.push(OsString::from("-f"));
        head.push(path.as_os_str().to_owned());
    }
}
