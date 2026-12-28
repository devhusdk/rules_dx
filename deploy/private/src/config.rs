use core::fmt;
use dx_error::stdio::counted;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use crate::Env;
use crate::github;
use crate::github::Attestation;
use crate::github::Notes;
use crate::signing::ImageSigning;
use crate::stage;
use serde::de::DeserializeOwned;
use std::fs;
use std::io::Write as _;

pub(crate) const DEPLOY_CONFIG_ENV: &str = "DX_DEPLOY_CONFIG";

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(
    tag = "kind",
    content = "config",
    rename_all = "snake_case",
    deny_unknown_fields
)]
#[non_exhaustive]
pub(crate) enum DeployConfig {
    AnsibleGalaxy(AnsibleGalaxyConfig),
    Archive(ArchiveConfig),
    BicepRegistry(BicepRegistryConfig),
    CloudflarePages(CloudflarePagesConfig),
    Conan(ConanConfig),
    Cpan(CpanConfig),
    Crates(CratesConfig),
    Github(GithubConfig),
    Hackage(HackageConfig),
    HelmChart(HelmChartConfig),
    Hex(HexConfig),
    HomebrewTap(HomebrewTapConfig),
    Luarocks(LuarocksConfig),
    Maven(MavenConfig),
    Npm(NpmConfig),
    Nuget(NugetConfig),
    Oci(OciConfig),
    Octopus(OctopusConfig),
    Opam(OpamConfig),
    Packagist(PackagistConfig),
    PowershellGallery(PowershellGalleryConfig),
    Pub(PubConfig),
    Pypi(PypiConfig),
    Rubygems(RubygemsConfig),
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct ArchiveConfig {
    #[serde(rename = "app_rloc")]
    pub app: String,
    #[serde(rename = "checksum_rloc")]
    pub checksum: String,
    #[serde(rename = "tarball_rloc")]
    pub tarball: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct GithubConfig {
    pub api_baseline: String,
    pub api_compat: String,
    #[serde(default)]
    pub apidiff_rloc: String,
    pub asset_rlocs: Vec<String>,
    #[serde(default)]
    pub attestations: Vec<Attestation>,
    #[serde(default)]
    pub cosign_rloc: String,
    #[serde(default)]
    pub cosign_sha256: String,
    #[serde(default)]
    pub cosign_version: String,
    pub deploy_name: String,
    #[serde(default)]
    pub gh_rloc: String,
    #[serde(default)]
    pub go_modules: Vec<String>,
    #[serde(default)]
    pub go_rloc: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub notes_diff: Vec<String>,
    #[serde(default)]
    pub notes_rloc: String,
    pub sign: String,
    pub tag: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct HomebrewTapConfig {
    pub binary: String,
    pub deploy_name: String,
    pub desc: String,
    pub formula: String,
    pub gh_rloc: String,
    pub homepage: String,
    pub release_rloc: String,
    pub repo: String,
    pub ruby_rloc: String,
    pub tap: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct CloudflarePagesConfig {
    pub account_id: String,
    pub branch: String,
    pub deploy_name: String,
    pub production_branch: String,
    pub project: String,
    pub site_rloc: String,
    pub wrangler_rloc: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct PypiConfig {
    pub api_baseline: String,
    pub api_compat: String,
    #[serde(default)]
    pub api_package: String,
    #[serde(default)]
    pub api_src: String,
    #[serde(default)]
    pub attestations_rloc: String,
    pub dist_name: String,
    #[serde(default)]
    pub griffe_rloc: String,
    pub registry_url: String,
    #[serde(default)]
    pub sdist_rloc: Option<String>,
    pub wheel_rloc: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct HelmChartConfig {
    pub deploy_name: String,
    pub files: Vec<crate::HelmFile>,
    pub helm_rloc: String,
    pub registry: String,
    pub repository: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct NpmConfig {
    pub api_baseline: String,
    pub api_compat: String,
    #[serde(default)]
    pub api_extractor_rloc: String,
    pub feed_rloc: String,
    #[serde(default)]
    pub node_rloc: String,
    #[serde(default)]
    pub npm_cli_rloc: String,
    pub tarball_rloc: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct NugetConfig {
    pub api_baseline: String,
    pub api_compat: String,
    #[serde(default)]
    pub apicompat_rloc: String,
    pub deploy_name: String,
    #[serde(default)]
    pub dotnet_rloc: String,
    pub nupkg_rloc: String,
    pub package_id: String,
    pub registry_url: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct CpanConfig {
    pub deploy_name: String,
    pub dist_rloc: String,
    pub package: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct ConanConfig {
    #[serde(default)]
    pub conan_rloc: String,
    pub deploy_name: String,
    pub package: String,
    pub recipe_rlocs: Vec<String>,
    pub remote: String,
    pub remote_url: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct HackageConfig {
    pub deploy_name: String,
    pub package: String,
    pub sdist_rloc: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct OpamConfig {
    pub deploy_name: String,
    pub opam_file_rloc: String,
    pub opam_rloc: String,
    pub package: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct PackagistConfig {
    pub composer_rloc: String,
    pub deploy_name: String,
    pub package: String,
    pub repository_url: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct LuarocksConfig {
    pub deploy_name: String,
    pub package: String,
    pub rockspec_rloc: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct PubConfig {
    pub api_baseline: String,
    pub api_compat: String,
    #[serde(default)]
    pub apitool_rloc: String,
    #[serde(default)]
    pub dart_rloc: String,
    #[serde(default)]
    pub flutter_apitool_rloc: String,
    #[serde(default)]
    pub flutter_dart_rloc: String,
    #[serde(default)]
    pub flutter_root_rloc: String,
    #[serde(default)]
    pub package_dir: String,
    pub package_name: String,
    pub package_rlocs: Vec<String>,
    pub registry_url: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct CratesConfig {
    pub api_baseline: String,
    pub api_compat: String,
    #[serde(default)]
    pub cargo_rloc: String,
    #[serde(default)]
    pub crate_dir: String,
    pub crate_name: String,
    pub crate_rlocs: Vec<String>,
    #[serde(default)]
    pub rustc_rloc: String,
    #[serde(default)]
    pub rustdoc_rloc: String,
    #[serde(default)]
    pub semver_checks_rloc: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct HexConfig {
    pub package_name: String,
    pub package_rlocs: Vec<String>,
    pub tool: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct AnsibleGalaxyConfig {
    pub collection_name: String,
    pub collection_rlocs: Vec<String>,
    pub galaxy_rloc: String,
    pub server_url: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct BicepRegistryConfig {
    pub bicep_rloc: String,
    pub file_rlocs: Vec<String>,
    pub module_rloc: String,
    pub registry: String,
    pub repository: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct PowershellGalleryConfig {
    pub module_name: String,
    pub module_rlocs: Vec<String>,
    pub pwsh_rloc: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct RubygemsConfig {
    pub gem_name: String,
    pub gem_rlocs: Vec<String>,
    #[serde(default)]
    pub ruby_rloc: String,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct MavenConfig {
    pub api_baseline: String,
    pub api_compat: String,
    pub artifact: String,
    pub group: String,
    #[serde(default)]
    pub japicmp_rloc: String,
    pub jar_rloc: String,
    #[serde(default)]
    pub java_rloc: String,
    #[serde(default)]
    pub javadoc_rloc: Option<String>,
    pub pom_rloc: String,
    #[serde(default)]
    pub sources_rloc: Option<String>,
    pub version: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct OciConfig {
    #[serde(default)]
    pub cosign_rloc: String,
    #[serde(default)]
    pub cosign_sha256: String,
    #[serde(default)]
    pub cosign_version: String,
    pub image_rloc: String,
    #[serde(default)]
    pub label: String,
    pub platform: String,
    pub registry: String,
    pub repository: String,
    #[serde(default)]
    pub sbom_rloc: String,
    #[serde(default = "default_scan")]
    pub scan: String,
    #[serde(default = "default_scan_severity")]
    pub scan_severity: String,
    #[serde(default = "default_oci_sign")]
    pub sign: String,
    pub tag: String,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub(crate) struct OctopusConfig {
    pub channel: String,
    pub deploy_name: String,
    pub deploy_to: Vec<String>,
    pub package: String,
    pub package_rloc: String,
    pub project: String,
    pub registry_url: String,
    pub space: String,
    pub version: String,
}

pub(crate) fn stdout_line(args: fmt::Arguments<'_>) {
    writeln!(io::stdout(), "{args}").unwrap_or_default();
}

pub(crate) fn stderr_line(args: fmt::Arguments<'_>) {
    writeln!(io::stderr(), "{args}").unwrap_or_default();
}

fn default_oci_sign() -> String {
    "off".to_owned()
}

fn default_scan() -> String {
    "fail".to_owned()
}

fn default_scan_severity() -> String {
    "HIGH".to_owned()
}

fn oci_sbom_line(env: &Env, rloc: &str) -> String {
    let base = rloc.rsplit('/').next().unwrap_or(rloc);
    let count = stage::resolve_runfile(env, rloc)
        .ok()
        .and_then(|path| dx_sbom::spdx_package_count(&path));
    count.map_or_else(
        || format!("  sbom: {base} is not a readable SPDX document"),
        |packages| {
            format!(
                "  sbom: {base} {}",
                counted(packages, "package", "packages")
            )
        },
    )
}

#[inline]
pub fn check_deploy_config(text: &str) -> serde_json::Result<()> {
    serde_json::from_str::<DeployConfig>(text).map(drop)
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ConfigError {
    #[error("invalid deploy config {}: {source}", .path.display())]
    Invalid {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{DEPLOY_CONFIG_ENV} is not valid UTF-8: {}", .0.to_string_lossy())]
    NotUtf8(OsString),
    #[error("cannot read deploy config {}: {source}", .path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot resolve {DEPLOY_CONFIG_ENV} '{rloc}': {source}")]
    Unresolved { rloc: String, source: io::Error },
    #[error("{DEPLOY_CONFIG_ENV} not set: run with bazel run or dx deploy")]
    Unset,
}

#[inline]
pub fn load_deploy_config<T>(env: &Env) -> Result<T, ConfigError>
where
    T: DeserializeOwned,
{
    load_deploy_config_from(env.var_os(DEPLOY_CONFIG_ENV).map(OsString::from), &|rloc| {
        stage::resolve_runfile(env, rloc)
    })
}

pub(crate) fn load_deploy_config_from<T>(
    raw_env: Option<OsString>,
    resolve: &dyn Fn(&str) -> io::Result<PathBuf>,
) -> Result<T, ConfigError>
where
    T: DeserializeOwned,
{
    let Some(raw) = raw_env.filter(|value| !value.is_empty()) else {
        return Err(ConfigError::Unset);
    };
    let direct = PathBuf::from(&raw);
    let path = if direct.is_absolute() {
        direct
    } else {
        let Some(rloc) = raw.to_str() else {
            return Err(ConfigError::NotUtf8(raw));
        };
        resolve(rloc).map_err(|source| ConfigError::Unresolved {
            rloc: rloc.to_owned(),
            source,
        })?
    };
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(source) => return Err(ConfigError::Read { path, source }),
    };
    serde_json::from_str(&text).map_err(|source| ConfigError::Invalid { path, source })
}

pub(crate) fn run_deploy_config(env: &Env, config: &DeployConfig, argv: &[String]) -> i32 {
    match *config {
        DeployConfig::Archive(ref archive) => {
            crate::archive_main(env, &archive.app, &archive.tarball, &archive.checksum, argv)
        }
        DeployConfig::Github(ref github) => github::github_main_checked(
            env,
            &github::ReleaseTarget {
                asset_rlocs: &github.asset_rlocs,
                deploy_name: &github.deploy_name,
                tag: &github.tag,
            },
            &github::ReleaseBody {
                notes: &Notes::from_config(&github.notes, &github.notes_rloc, &github.notes_diff),
                attestations: &github.attestations,
                gh_rloc: &github.gh_rloc,
            },
            &github::GoApi {
                mode: &github.api_compat,
                baseline: &github.api_baseline,
                apidiff_rloc: &github.apidiff_rloc,
                go_rloc: &github.go_rloc,
                modules: &github.go_modules,
            },
            &github::Signing {
                mode: &github.sign,
                cosign_rloc: &github.cosign_rloc,
                cosign_version: &github.cosign_version,
                cosign_sha256: &github.cosign_sha256,
            },
            argv,
        ),
        DeployConfig::HomebrewTap(ref tap) => crate::homebrew_tap_main(
            env,
            &crate::HomebrewLaunch {
                release_rloc: &tap.release_rloc,
                deploy_name: &tap.deploy_name,
                repo: &tap.repo,
                tap: &tap.tap,
                formula: &tap.formula,
                binary: &tap.binary,
                desc: &tap.desc,
                homepage: &tap.homepage,
                ruby_rloc: &tap.ruby_rloc,
                gh_rloc: &tap.gh_rloc,
            },
            argv,
        ),
        DeployConfig::CloudflarePages(ref pages) => crate::cloudflare_pages_main(
            env,
            &crate::PagesLaunch {
                deploy_name: &pages.deploy_name,
                account_id: &pages.account_id,
                project: &pages.project,
                branch: &pages.branch,
                production_branch: &pages.production_branch,
                site_rloc: &pages.site_rloc,
                wrangler_rloc: &pages.wrangler_rloc,
            },
            argv,
        ),
        DeployConfig::Pypi(ref pypi) => crate::pypi_main_checked(
            env,
            &pypi.wheel_rloc,
            pypi.sdist_rloc.as_deref().unwrap_or(""),
            &pypi.dist_name,
            &pypi.registry_url,
            &crate::PypiApiCheck {
                mode: &pypi.api_compat,
                baseline: &pypi.api_baseline,
                package: &pypi.api_package,
                src: &pypi.api_src,
                griffe_rloc: &pypi.griffe_rloc,
                attestations_rloc: &pypi.attestations_rloc,
            },
            argv,
        ),
        DeployConfig::HelmChart(ref helm) => crate::helm_main(
            env,
            &crate::HelmLaunch {
                deploy_name: &helm.deploy_name,
                version: &helm.version,
                registry: &helm.registry,
                repository: &helm.repository,
                helm_rloc: &helm.helm_rloc,
                files: &helm.files,
            },
            argv,
        ),
        DeployConfig::Npm(ref npm) => crate::npm_deploy_main_checked(
            env,
            argv,
            &npm.feed_rloc,
            &npm.tarball_rloc,
            &crate::NpmApiSettings {
                api_compat: &npm.api_compat,
                api_baseline: &npm.api_baseline,
                api_extractor_rloc: &npm.api_extractor_rloc,
                node_rloc: &npm.node_rloc,
                npm_cli_rloc: &npm.npm_cli_rloc,
            },
        ),
        DeployConfig::Nuget(ref nuget) => crate::nuget_main_checked(
            env,
            &crate::NugetPackage {
                rloc: &nuget.nupkg_rloc,
                deploy_name: &nuget.deploy_name,
                id: &nuget.package_id,
                version: &nuget.version,
            },
            &nuget.registry_url,
            &crate::NugetApiCheck {
                mode: &nuget.api_compat,
                baseline: &nuget.api_baseline,
                dotnet_rloc: &nuget.dotnet_rloc,
                apicompat_rloc: &nuget.apicompat_rloc,
            },
            argv,
        ),
        DeployConfig::Cpan(ref cpan) => crate::cpan_main(
            env,
            &cpan.dist_rloc,
            &cpan.deploy_name,
            &cpan.package,
            &cpan.version,
            argv,
        ),
        DeployConfig::Conan(ref conan) => crate::conan_main(
            env,
            &crate::ConanLaunch {
                recipe_rlocs: &conan.recipe_rlocs,
                deploy_name: &conan.deploy_name,
                package: &conan.package,
                version: &conan.version,
                remote: &conan.remote,
                remote_url: &conan.remote_url,
                conan_rloc: &conan.conan_rloc,
            },
            argv,
        ),
        DeployConfig::Hackage(ref hackage) => crate::hackage_main(
            env,
            &hackage.sdist_rloc,
            &hackage.deploy_name,
            &hackage.package,
            &hackage.version,
            argv,
        ),
        DeployConfig::Opam(ref opam) => crate::opam_main(
            env,
            &opam.opam_rloc,
            &opam.opam_file_rloc,
            &opam.deploy_name,
            &opam.package,
            &opam.version,
            argv,
        ),
        DeployConfig::Packagist(ref packagist) => crate::packagist_main(
            env,
            &packagist.composer_rloc,
            &packagist.deploy_name,
            &packagist.package,
            &packagist.repository_url,
            argv,
        ),
        DeployConfig::Luarocks(ref luarocks) => crate::luarocks_main(
            env,
            &luarocks.rockspec_rloc,
            &luarocks.deploy_name,
            &luarocks.package,
            &luarocks.version,
            argv,
        ),
        DeployConfig::Crates(ref crates) => crate::crates_main_checked(
            env,
            &crates.crate_rlocs,
            &crates.crate_name,
            &crates.version,
            &crate::CratesApiCheck {
                api_compat: &crates.api_compat,
                api_baseline: &crates.api_baseline,
                semver_checks_rloc: &crates.semver_checks_rloc,
                crate_dir: &crates.crate_dir,
                cargo_rloc: &crates.cargo_rloc,
                rustc_rloc: &crates.rustc_rloc,
                rustdoc_rloc: &crates.rustdoc_rloc,
            },
            argv,
        ),
        DeployConfig::Pub(ref pub_config) => crate::pub_main_checked(
            env,
            &pub_config.package_rlocs,
            &pub_config.package_name,
            &pub_config.version,
            &pub_config.registry_url,
            &crate::PubApiCheck {
                mode: &pub_config.api_compat,
                baseline: &pub_config.api_baseline,
                dart_rloc: &pub_config.dart_rloc,
                apitool_rloc: &pub_config.apitool_rloc,
                flutter_apitool_rloc: &pub_config.flutter_apitool_rloc,
                flutter_dart_rloc: &pub_config.flutter_dart_rloc,
                flutter_root_rloc: &pub_config.flutter_root_rloc,
                package_dir: &pub_config.package_dir,
            },
            argv,
        ),
        DeployConfig::Hex(ref hex) => crate::hex_main(
            env,
            &hex.package_rlocs,
            &hex.package_name,
            &hex.version,
            &hex.tool,
            argv,
        ),
        DeployConfig::AnsibleGalaxy(ref galaxy) => crate::ansible_galaxy_main(
            env,
            &crate::AnsibleGalaxySpec {
                collection_rlocs: &galaxy.collection_rlocs,
                collection_name: &galaxy.collection_name,
                version: &galaxy.version,
                server_url: &galaxy.server_url,
                galaxy_rloc: &galaxy.galaxy_rloc,
            },
            argv,
        ),
        DeployConfig::BicepRegistry(ref bicep) => crate::bicep_registry_main(
            env,
            &crate::BicepRegistrySpec {
                file_rlocs: &bicep.file_rlocs,
                module_rloc: &bicep.module_rloc,
                registry: &bicep.registry,
                repository: &bicep.repository,
                version: &bicep.version,
                bicep_rloc: &bicep.bicep_rloc,
            },
            argv,
        ),
        DeployConfig::PowershellGallery(ref gallery) => crate::powershell_gallery_main(
            env,
            &gallery.module_rlocs,
            &gallery.module_name,
            &gallery.version,
            &gallery.pwsh_rloc,
            argv,
        ),
        DeployConfig::Rubygems(ref rubygems) => crate::rubygems_main(
            env,
            &rubygems.gem_rlocs,
            &rubygems.gem_name,
            &rubygems.version,
            &rubygems.ruby_rloc,
            argv,
        ),
        DeployConfig::Maven(ref maven) => crate::maven_main(
            env,
            &crate::MavenLaunch {
                jar_rloc: &maven.jar_rloc,
                pom_rloc: &maven.pom_rloc,
                sources_rloc: maven.sources_rloc.as_deref().unwrap_or(""),
                javadoc_rloc: maven.javadoc_rloc.as_deref().unwrap_or(""),
                group: &maven.group,
                artifact: &maven.artifact,
                version: &maven.version,
                api_compat: &maven.api_compat,
                api_baseline: &maven.api_baseline,
                japicmp_rloc: &maven.japicmp_rloc,
                java_rloc: &maven.java_rloc,
            },
            argv,
        ),
        DeployConfig::Oci(ref oci) => {
            let Some(scan) = crate::ScanMode::parse(&oci.scan) else {
                stderr_line(format_args!(
                    "oci_deploy: scan '{}': want off, warn or fail",
                    oci.scan
                ));
                return 2;
            };
            let code = crate::oci_main(
                env,
                &oci.image_rloc,
                &crate::OciTarget {
                    registry: &oci.registry,
                    repository: &oci.repository,
                    tag: &oci.tag,
                    platform: &oci.platform,
                },
                &crate::OciChecks {
                    scan,
                    scan_severity: oci.scan_severity.clone(),
                    label: oci.label.clone(),
                    signing: ImageSigning {
                        mode: oci.sign.clone(),
                        cosign_rloc: oci.cosign_rloc.clone(),
                        cosign_version: oci.cosign_version.clone(),
                        cosign_sha256: oci.cosign_sha256.clone(),
                        sbom_rloc: oci.sbom_rloc.clone(),
                    },
                },
                argv,
            );
            if code == 0 && !oci.sbom_rloc.is_empty() {
                stdout_line(format_args!("{}", oci_sbom_line(env, &oci.sbom_rloc)));
            }
            code
        }
        DeployConfig::Octopus(ref octopus) => crate::octopus_main(
            env,
            &crate::OctopusLaunch {
                package_rloc: &octopus.package_rloc,
                package: &octopus.package,
                deploy_name: &octopus.deploy_name,
                project: &octopus.project,
                channel: &octopus.channel,
                version: &octopus.version,
                deploy_to: &octopus.deploy_to,
                space_default: &octopus.space,
                url_default: &octopus.registry_url,
            },
            argv,
        ),
    }
}

#[inline]
#[must_use]
pub fn deploy_tool_main(argv: &[String]) -> i32 {
    deploy_tool_main_in(&Env::process(), argv)
}

fn deploy_tool_main_in(env: &Env, argv: &[String]) -> i32 {
    match load_deploy_config::<DeployConfig>(env) {
        Ok(config) => run_deploy_config(env, &config, argv),
        Err(error) => {
            stderr_line(format_args!("deploy_tool: {error}"));
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::scratch_dir;

    fn parse(text: &str) -> Result<DeployConfig, String> {
        let dir = scratch_dir();
        let path = dir.path().join("demo.deploy.json");
        fs::write(&path, text).map_err(|error| format!("cannot write config: {error}"))?;
        load_deploy_config_from(Some(path.into_os_string()), &no_runfiles)
            .map_err(|error| error.to_string())
    }

    fn no_runfiles(_: &str) -> io::Result<PathBuf> {
        Err(io::Error::new(io::ErrorKind::NotFound, "runfile not found"))
    }

    #[test]
    fn an_archive_config_round_trips() {
        let config = parse(
            r#"{"kind":"archive","config":{"app_rloc":"_main/a.txt","tarball_rloc":"_main/a.tar.gz","checksum_rloc":"_main/a.tar.gz.sha256"}}"#,
        );
        assert_eq!(
            config,
            Ok(DeployConfig::Archive(ArchiveConfig {
                app: "_main/a.txt".to_owned(),
                tarball: "_main/a.tar.gz".to_owned(),
                checksum: "_main/a.tar.gz.sha256".to_owned(),
            }))
        );
    }

    #[test]
    fn an_archive_config_rejects_a_size_budget() {
        let config = parse(
            r#"{"kind":"archive","config":{"app_rloc":"_main/a.txt","tarball_rloc":"_main/a.tar.gz","checksum_rloc":"_main/a.tar.gz.sha256","size_budget":"25MB"}}"#,
        );
        let _failure = config.expect_err("expected an error");
    }

    #[test]
    fn an_oci_sbom_line_names_an_unreadable_document() {
        assert_eq!(
            oci_sbom_line(&Env::default(), "_main/none/s.spdx.json"),
            "  sbom: s.spdx.json is not a readable SPDX document"
        );
    }

    #[test]
    fn an_oci_config_carries_the_sbom() {
        let config = parse(
            r#"{"kind":"oci","config":{"image_rloc":"i","registry":"r","repository":"p","tag":"t","platform":"linux/amd64","sbom_rloc":"_main/s.spdx.json"}}"#,
        );
        assert_eq!(
            config,
            Ok(DeployConfig::Oci(OciConfig {
                image_rloc: "i".to_owned(),
                label: String::new(),
                registry: "r".to_owned(),
                repository: "p".to_owned(),
                tag: "t".to_owned(),
                platform: "linux/amd64".to_owned(),
                scan: "fail".to_owned(),
                scan_severity: "HIGH".to_owned(),
                sbom_rloc: "_main/s.spdx.json".to_owned(),
                sign: "off".to_owned(),
                cosign_rloc: String::new(),
                cosign_version: String::new(),
                cosign_sha256: String::new(),
            }))
        );
    }

    fn github_config(fields: &str) -> String {
        format!(
            r#"{{"config":{{"deploy_name":"demo","tag":"v1.0.0","api_compat":"off","api_baseline":"registry","sign":"off",{fields}}},"kind":"github"}}"#
        )
    }

    #[test]
    fn a_github_config_round_trips() {
        let config = parse(&github_config(r#""asset_rlocs":["_main/a","x;y"]"#));
        assert_eq!(
            config,
            Ok(DeployConfig::Github(GithubConfig {
                deploy_name: "demo".to_owned(),
                tag: "v1.0.0".to_owned(),
                asset_rlocs: vec!["_main/a".to_owned(), "x;y".to_owned()],
                notes: String::new(),
                notes_rloc: String::new(),
                notes_diff: Vec::new(),
                api_compat: "off".to_owned(),
                api_baseline: "registry".to_owned(),
                apidiff_rloc: String::new(),
                go_rloc: String::new(),
                go_modules: Vec::new(),
                sign: "off".to_owned(),
                cosign_rloc: String::new(),
                cosign_version: String::new(),
                cosign_sha256: String::new(),
                gh_rloc: String::new(),
                attestations: Vec::new(),
            }))
        );
    }

    #[test]
    fn a_github_config_carries_its_attestations() {
        let manifest = format!("_main/{}", dx_ecosystems::Ecosystem::Cargo.manifest_name());
        let config = parse(&github_config(&format!(
            r#""asset_rlocs":[],"attestations":[{{"registry":"crates","rlocs":["{manifest}"],"crate_name":"demo","version":"1.0.0","attach":true}}]"#,
        )));
        let Ok(DeployConfig::Github(github)) = config else {
            panic!("{config:?}");
        };
        assert_eq!(
            github.attestations,
            vec![Attestation {
                registry: "crates".to_owned(),
                rlocs: vec![manifest],
                crate_name: "demo".to_owned(),
                version: "1.0.0".to_owned(),
                attach: true,
            }]
        );
    }

    #[test]
    fn a_cloudflare_config_round_trips() {
        let config = parse(
            r#"{"kind":"cloudflare_pages","config":{"deploy_name":"demo","account_id":"0123","project":"p","branch":"feature/\"q\"","production_branch":"main","site_rloc":"_main/site","wrangler_rloc":"_main/wrangler"}}"#,
        );
        assert_eq!(
            config,
            Ok(DeployConfig::CloudflarePages(CloudflarePagesConfig {
                deploy_name: "demo".to_owned(),
                account_id: "0123".to_owned(),
                project: "p".to_owned(),
                branch: "feature/\"q\"".to_owned(),
                production_branch: "main".to_owned(),
                site_rloc: "_main/site".to_owned(),
                wrangler_rloc: "_main/wrangler".to_owned(),
            }))
        );
    }

    #[test]
    fn the_new_kinds_round_trip() {
        assert_eq!(
            parse(
                r#"{"kind":"pypi","config":{"wheel_rloc":"w","sdist_rloc":"s","dist_name":"d","registry_url":"https://x","api_compat":"off","api_baseline":"registry"}}"#
            ),
            Ok(DeployConfig::Pypi(PypiConfig {
                wheel_rloc: "w".to_owned(),
                sdist_rloc: Some("s".to_owned()),
                dist_name: "d".to_owned(),
                registry_url: "https://x".to_owned(),
                api_compat: "off".to_owned(),
                api_baseline: "registry".to_owned(),
                api_package: String::new(),
                api_src: String::new(),
                griffe_rloc: String::new(),
                attestations_rloc: String::new(),
            }))
        );
        assert_eq!(
            parse(
                r#"{"kind":"npm","config":{"feed_rloc":"f","tarball_rloc":"t","api_compat":"fail","api_baseline":"git","api_extractor_rloc":"x","node_rloc":"n","npm_cli_rloc":"c"}}"#
            ),
            Ok(DeployConfig::Npm(NpmConfig {
                feed_rloc: "f".to_owned(),
                tarball_rloc: "t".to_owned(),
                api_compat: "fail".to_owned(),
                api_baseline: "git".to_owned(),
                api_extractor_rloc: "x".to_owned(),
                node_rloc: "n".to_owned(),
                npm_cli_rloc: "c".to_owned(),
            }))
        );
        assert_eq!(
            parse(
                r#"{"kind":"nuget","config":{"nupkg_rloc":"n","deploy_name":"d","package_id":"","version":"1.0.0","registry_url":"https://x","api_compat":"off","api_baseline":"registry"}}"#
            ),
            Ok(DeployConfig::Nuget(NugetConfig {
                nupkg_rloc: "n".to_owned(),
                deploy_name: "d".to_owned(),
                package_id: String::new(),
                version: "1.0.0".to_owned(),
                registry_url: "https://x".to_owned(),
                api_compat: "off".to_owned(),
                api_baseline: "registry".to_owned(),
                dotnet_rloc: String::new(),
                apicompat_rloc: String::new(),
            }))
        );
        assert_eq!(
            parse(
                r#"{"kind":"nuget","config":{"nupkg_rloc":"n","deploy_name":"d","package_id":"","version":"1.0.0","registry_url":"https://x","api_compat":"fail","api_baseline":"git","dotnet_rloc":"dn","apicompat_rloc":"ac"}}"#
            ),
            Ok(DeployConfig::Nuget(NugetConfig {
                nupkg_rloc: "n".to_owned(),
                deploy_name: "d".to_owned(),
                package_id: String::new(),
                version: "1.0.0".to_owned(),
                registry_url: "https://x".to_owned(),
                api_compat: "fail".to_owned(),
                api_baseline: "git".to_owned(),
                dotnet_rloc: "dn".to_owned(),
                apicompat_rloc: "ac".to_owned(),
            }))
        );
        assert_eq!(
            parse(
                r#"{"kind":"crates","config":{"crate_rlocs":["a;b","c,d"],"crate_name":"c","version":"1.0.0","api_compat":"fail","api_baseline":"registry","cargo_rloc":"c","rustc_rloc":"r","rustdoc_rloc":"d"}}"#
            ),
            Ok(DeployConfig::Crates(CratesConfig {
                crate_rlocs: vec!["a;b".to_owned(), "c,d".to_owned()],
                crate_name: "c".to_owned(),
                version: "1.0.0".to_owned(),
                api_compat: "fail".to_owned(),
                api_baseline: "registry".to_owned(),
                crate_dir: String::new(),
                semver_checks_rloc: String::new(),
                cargo_rloc: "c".to_owned(),
                rustc_rloc: "r".to_owned(),
                rustdoc_rloc: "d".to_owned(),
            }))
        );
        assert_eq!(
            parse(
                r#"{"kind":"rubygems","config":{"gem_rlocs":["a","b"],"gem_name":"g","version":"1.0.0","ruby_rloc":"r/bin/ruby"}}"#
            ),
            Ok(DeployConfig::Rubygems(RubygemsConfig {
                gem_rlocs: vec!["a".to_owned(), "b".to_owned()],
                gem_name: "g".to_owned(),
                version: "1.0.0".to_owned(),
                ruby_rloc: "r/bin/ruby".to_owned(),
            }))
        );
        assert_eq!(
            parse(
                r#"{"kind":"maven","config":{"jar_rloc":"j","pom_rloc":"p","sources_rloc":"s","group":"g","artifact":"a","version":"1","api_compat":"off","api_baseline":"registry"}}"#
            ),
            Ok(DeployConfig::Maven(MavenConfig {
                jar_rloc: "j".to_owned(),
                pom_rloc: "p".to_owned(),
                sources_rloc: Some("s".to_owned()),
                javadoc_rloc: None,
                group: "g".to_owned(),
                artifact: "a".to_owned(),
                version: "1".to_owned(),
                api_compat: "off".to_owned(),
                api_baseline: "registry".to_owned(),
                japicmp_rloc: String::new(),
                java_rloc: String::new(),
            }))
        );
        assert_eq!(
            parse(
                r#"{"kind":"oci","config":{"image_rloc":"i","registry":"r","repository":"p","tag":"t","platform":"linux/amd64"}}"#
            ),
            Ok(DeployConfig::Oci(OciConfig {
                image_rloc: "i".to_owned(),
                label: String::new(),
                registry: "r".to_owned(),
                repository: "p".to_owned(),
                tag: "t".to_owned(),
                platform: "linux/amd64".to_owned(),
                scan: "fail".to_owned(),
                scan_severity: "HIGH".to_owned(),
                sbom_rloc: String::new(),
                sign: "off".to_owned(),
                cosign_rloc: String::new(),
                cosign_version: String::new(),
                cosign_sha256: String::new(),
            }))
        );
        assert_eq!(
            parse(
                r#"{"kind":"octopus","config":{"package_rloc":"p","package":"pk","deploy_name":"d","project":"x","channel":"c","version":"1","deploy_to":["A,B","C"],"space":"","registry_url":"https://x"}}"#
            ),
            Ok(DeployConfig::Octopus(OctopusConfig {
                package_rloc: "p".to_owned(),
                package: "pk".to_owned(),
                deploy_name: "d".to_owned(),
                project: "x".to_owned(),
                channel: "c".to_owned(),
                version: "1".to_owned(),
                deploy_to: vec!["A,B".to_owned(), "C".to_owned()],
                space: String::new(),
                registry_url: "https://x".to_owned(),
            }))
        );
    }

    #[test]
    fn the_staged_registry_kinds_parse() {
        for (text, want) in [
            (
                r#"{"kind":"ansible_galaxy","config":{"collection_name":"dx.demo","collection_rlocs":["g"],"galaxy_rloc":"a","server_url":"https://x","version":""}}"#,
                "AnsibleGalaxy",
            ),
            (
                r#"{"kind":"bicep_registry","config":{"bicep_rloc":"b","file_rlocs":["m"],"module_rloc":"m","registry":"r","repository":"p","version":"1.0.0"}}"#,
                "BicepRegistry",
            ),
            (
                r#"{"kind":"powershell_gallery","config":{"module_name":"Demo","module_rlocs":["d"],"pwsh_rloc":"p","version":""}}"#,
                "PowershellGallery",
            ),
        ] {
            let config = parse(text).expect(text);
            assert!(format!("{config:?}").starts_with(want), "{config:?}");
        }
    }

    #[test]
    fn a_missing_optional_rloc_parses_to_none() {
        let config = parse(
            r#"{"kind":"pypi","config":{"wheel_rloc":"w","dist_name":"d","registry_url":"https://x","api_compat":"off","api_baseline":"registry"}}"#,
        );
        assert!(
            matches!(&config, Ok(DeployConfig::Pypi(pypi)) if pypi.sdist_rloc.is_none()),
            "{config:?}"
        );
    }

    #[test]
    fn an_unknown_field_on_a_new_kind_is_rejected() {
        let error = parse(
            r#"{"kind":"oci","config":{"image_rloc":"i","registry":"r","repository":"p","tag":"t","platform":"x","extra":1}}"#,
        )
        .expect_err("unknown field");
        assert!(error.contains("unknown field `extra`"), "{error}");
    }

    #[test]
    fn bad_configs_fail_with_a_clear_message() {
        for (text, want) in [
            (r#"{"kind":"ftp","config":{}}"#, "unknown variant `ftp`"),
            (
                r#"{"kind":"archive","config":{"app_rloc":"a","tarball_rloc":"b","checksum_rloc":"c","extra":"d"}}"#,
                "unknown field `extra`",
            ),
            (
                r#"{"kind":"archive","config":{"app_rloc":"a","tarball_rloc":"b"}}"#,
                "missing field `checksum_rloc`",
            ),
            (
                r#"{"kind":"github","config":{"deploy_name":"a","tag":"b","asset_rlocs":[],"api_compat":"off","api_baseline":"registry","sign":"off"},"extra":1}"#,
                "string \"extra\", expected \"kind\" or \"config\"",
            ),
            ("not json", "invalid deploy config"),
        ] {
            let error = parse(text).expect_err(text);
            assert!(error.contains("invalid deploy config"), "{error}");
            assert!(error.contains(want), "{text}: {error}");
        }
    }

    #[test]
    fn a_missing_variable_names_how_to_run() {
        for raw in [None, Some(OsString::new())] {
            let error = load_deploy_config_from::<DeployConfig>(raw, &no_runfiles)
                .expect_err("unset config");
            assert_eq!(
                error.to_string(),
                "DX_DEPLOY_CONFIG not set: run with bazel run or dx deploy"
            );
        }
    }

    #[test]
    fn a_bad_path_names_the_path() {
        let dir = scratch_dir();
        let absent = dir.path().join("absent.deploy.json");
        let error = load_deploy_config_from::<DeployConfig>(
            Some(absent.clone().into_os_string()),
            &no_runfiles,
        )
        .expect_err("absent config");
        assert!(
            matches!(&error, ConfigError::Read { path, .. } if *path == absent),
            "{error:?}"
        );
        let error_next = load_deploy_config_from::<DeployConfig>(
            Some(OsString::from("_main/absent.deploy.json")),
            &no_runfiles,
        )
        .expect_err("absent rlocation");
        assert_eq!(
            error_next.to_string(),
            "cannot resolve DX_DEPLOY_CONFIG '_main/absent.deploy.json': runfile not found"
        );
    }

    #[test]
    fn an_rlocation_resolves_through_runfiles() {
        let dir = scratch_dir();
        let path = dir.path().join("demo.deploy.json");
        fs::write(
            &path,
            r#"{"kind":"github","config":{"deploy_name":"d","tag":"t","asset_rlocs":[],"api_compat":"off","api_baseline":"registry","sign":"off"}}"#,
        )
        .expect("write config");
        let resolve = |rloc: &str| match rloc {
            "_main/demo.deploy.json" => Ok(path.clone()),
            other => no_runfiles(other),
        };
        let config = load_deploy_config_from::<DeployConfig>(
            Some(OsString::from("_main/demo.deploy.json")),
            &resolve,
        );
        assert!(matches!(config, Ok(DeployConfig::Github(_))), "{config:?}");
    }

    #[test]
    fn loading_reads_the_variable() {
        let dir = scratch_dir();
        let path = dir.path().join("demo.deploy.json");
        fs::write(
            &path,
            r#"{"kind":"github","config":{"deploy_name":"d","tag":"t","asset_rlocs":[],"api_compat":"off","api_baseline":"registry","sign":"off"}}"#,
        )
        .expect("write config");
        let text = path.to_string_lossy().into_owned();
        let present = Env::from([(DEPLOY_CONFIG_ENV, text.as_str())]);
        let config = load_deploy_config::<DeployConfig>(&present);
        assert!(matches!(config, Ok(DeployConfig::Github(_))), "{config:?}");
        let missing = dir
            .path()
            .join("absent.json")
            .to_string_lossy()
            .into_owned();
        let absent = Env::from([(DEPLOY_CONFIG_ENV, missing.as_str())]);
        let error = load_deploy_config::<DeployConfig>(&absent).expect_err("expected an error");
        assert!(matches!(error, ConfigError::Read { .. }), "{error:?}");
    }

    #[test]
    fn the_tool_exits_2_without_a_config() {
        assert_eq!(
            deploy_tool_main_in(&Env::default(), &["deploy_tool".to_owned()]),
            2i32
        );
    }

    #[test]
    fn every_kind_dispatches_to_its_main() {
        let argv = vec!["prog".to_owned(), "out".to_owned(), "extra".to_owned()];
        let configs = [
            DeployConfig::Archive(ArchiveConfig {
                app: "a".to_owned(),
                tarball: "b".to_owned(),
                checksum: "c".to_owned(),
            }),
            DeployConfig::Github(GithubConfig {
                deploy_name: "demo".to_owned(),
                tag: "v1.0.0".to_owned(),
                asset_rlocs: vec!["a".to_owned()],
                notes: String::new(),
                notes_rloc: String::new(),
                notes_diff: Vec::new(),
                api_compat: "off".to_owned(),
                api_baseline: "registry".to_owned(),
                apidiff_rloc: String::new(),
                go_rloc: String::new(),
                go_modules: Vec::new(),
                sign: "off".to_owned(),
                cosign_rloc: String::new(),
                cosign_version: String::new(),
                cosign_sha256: String::new(),
                gh_rloc: String::new(),
                attestations: Vec::new(),
            }),
            DeployConfig::HomebrewTap(HomebrewTapConfig {
                release_rloc: "a".to_owned(),
                deploy_name: "demo".to_owned(),
                repo: "org/demo".to_owned(),
                tap: "org/homebrew-tap".to_owned(),
                formula: "demo".to_owned(),
                binary: "demo".to_owned(),
                desc: "demo".to_owned(),
                homepage: "https://example.invalid".to_owned(),
                ruby_rloc: "ruby".to_owned(),
                gh_rloc: "gh".to_owned(),
            }),
            DeployConfig::CloudflarePages(CloudflarePagesConfig {
                deploy_name: "demo".to_owned(),
                account_id: "0123456789abcdef0123456789abcdef".to_owned(),
                project: "demo".to_owned(),
                branch: "main".to_owned(),
                production_branch: "main".to_owned(),
                site_rloc: "site".to_owned(),
                wrangler_rloc: "wrangler".to_owned(),
            }),
            DeployConfig::Pypi(PypiConfig {
                wheel_rloc: "a".to_owned(),
                sdist_rloc: None,
                dist_name: "demo".to_owned(),
                registry_url: "https://pypi.invalid".to_owned(),
                api_compat: "off".to_owned(),
                api_baseline: "registry".to_owned(),
                api_package: String::new(),
                api_src: String::new(),
                griffe_rloc: String::new(),
                attestations_rloc: String::new(),
            }),
            DeployConfig::HelmChart(HelmChartConfig {
                deploy_name: "demo".to_owned(),
                version: "1.0.0".to_owned(),
                registry: "registry.invalid".to_owned(),
                repository: String::new(),
                helm_rloc: "helm".to_owned(),
                files: Vec::new(),
            }),
            DeployConfig::Npm(NpmConfig {
                feed_rloc: "a".to_owned(),
                tarball_rloc: "b".to_owned(),
                api_compat: "off".to_owned(),
                api_baseline: "registry".to_owned(),
                api_extractor_rloc: String::new(),
                node_rloc: String::new(),
                npm_cli_rloc: String::new(),
            }),
            DeployConfig::Nuget(NugetConfig {
                nupkg_rloc: "a".to_owned(),
                deploy_name: "demo".to_owned(),
                package_id: String::new(),
                version: String::new(),
                registry_url: "https://nuget.invalid".to_owned(),
                api_compat: "off".to_owned(),
                api_baseline: "registry".to_owned(),
                dotnet_rloc: String::new(),
                apicompat_rloc: String::new(),
            }),
            DeployConfig::Cpan(CpanConfig {
                dist_rloc: "a".to_owned(),
                deploy_name: "demo".to_owned(),
                package: String::new(),
                version: String::new(),
            }),
            DeployConfig::Conan(ConanConfig {
                recipe_rlocs: vec!["a".to_owned()],
                deploy_name: "demo".to_owned(),
                package: "demo".to_owned(),
                version: String::new(),
                remote: "dx".to_owned(),
                remote_url: "https://conan.invalid".to_owned(),
                conan_rloc: String::new(),
            }),
            DeployConfig::Hackage(HackageConfig {
                sdist_rloc: "a".to_owned(),
                deploy_name: "demo".to_owned(),
                package: String::new(),
                version: String::new(),
            }),
            DeployConfig::Opam(OpamConfig {
                deploy_name: "demo".to_owned(),
                opam_file_rloc: "a".to_owned(),
                opam_rloc: "b".to_owned(),
                package: "demo".to_owned(),
                version: "1.0.0".to_owned(),
            }),
            DeployConfig::Packagist(PackagistConfig {
                composer_rloc: "a".to_owned(),
                deploy_name: "demo".to_owned(),
                package: "acme/demo".to_owned(),
                repository_url: "https://github.com/acme/demo".to_owned(),
            }),
            DeployConfig::Luarocks(LuarocksConfig {
                rockspec_rloc: "a".to_owned(),
                deploy_name: "demo".to_owned(),
                package: String::new(),
                version: String::new(),
            }),
            DeployConfig::Crates(CratesConfig {
                crate_rlocs: vec!["a".to_owned()],
                crate_name: "demo".to_owned(),
                version: "1.0.0".to_owned(),
                api_compat: "off".to_owned(),
                api_baseline: "registry".to_owned(),
                crate_dir: String::new(),
                semver_checks_rloc: String::new(),
                cargo_rloc: String::new(),
                rustc_rloc: String::new(),
                rustdoc_rloc: String::new(),
            }),
            DeployConfig::Rubygems(RubygemsConfig {
                gem_rlocs: vec!["a".to_owned()],
                gem_name: "demo".to_owned(),
                version: "1.0.0".to_owned(),
                ruby_rloc: String::new(),
            }),
            DeployConfig::Maven(MavenConfig {
                jar_rloc: "a".to_owned(),
                pom_rloc: "b".to_owned(),
                sources_rloc: None,
                javadoc_rloc: None,
                group: "g".to_owned(),
                artifact: "a".to_owned(),
                version: "1.0.0".to_owned(),
                api_compat: "off".to_owned(),
                api_baseline: "registry".to_owned(),
                japicmp_rloc: String::new(),
                java_rloc: String::new(),
            }),
            DeployConfig::Oci(OciConfig {
                image_rloc: "a".to_owned(),
                label: String::new(),
                registry: "ghcr.io".to_owned(),
                repository: "demo".to_owned(),
                tag: "latest".to_owned(),
                platform: "linux/amd64".to_owned(),
                scan: "fail".to_owned(),
                scan_severity: "HIGH".to_owned(),
                sbom_rloc: String::new(),
                sign: "off".to_owned(),
                cosign_rloc: String::new(),
                cosign_version: String::new(),
                cosign_sha256: String::new(),
            }),
            DeployConfig::Octopus(OctopusConfig {
                package_rloc: "a".to_owned(),
                package: "demo".to_owned(),
                deploy_name: "demo".to_owned(),
                project: "demo".to_owned(),
                channel: "Default".to_owned(),
                version: "1.0.0".to_owned(),
                deploy_to: vec!["Production".to_owned()],
                space: String::new(),
                registry_url: "https://octopus.invalid".to_owned(),
            }),
            DeployConfig::AnsibleGalaxy(AnsibleGalaxyConfig {
                collection_name: "dx.demo".to_owned(),
                collection_rlocs: vec!["a".to_owned()],
                galaxy_rloc: "galaxy".to_owned(),
                server_url: "https://galaxy.invalid".to_owned(),
                version: "1.0.0".to_owned(),
            }),
            DeployConfig::BicepRegistry(BicepRegistryConfig {
                bicep_rloc: "bicep".to_owned(),
                file_rlocs: vec!["a".to_owned()],
                module_rloc: "a".to_owned(),
                registry: "registry.invalid".to_owned(),
                repository: "demo".to_owned(),
                version: "1.0.0".to_owned(),
            }),
            DeployConfig::PowershellGallery(PowershellGalleryConfig {
                module_name: "Demo".to_owned(),
                module_rlocs: vec!["a".to_owned()],
                pwsh_rloc: "pwsh".to_owned(),
                version: "1.0.0".to_owned(),
            }),
        ];
        for config in &configs {
            assert_eq!(
                run_deploy_config(&Env::default(), config, &argv),
                1i32,
                "{config:?}"
            );
        }
    }
}
