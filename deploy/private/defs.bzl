"""Public entry point of the deploy rules."""

load(":ansible_galaxy.bzl", _ansible_galaxy_deploy = "ansible_galaxy_deploy")
load(":archive.bzl", _archive_deploy = "archive_deploy", _consumer_archive = "consumer_archive")
load(":bicep_registry.bzl", _bicep_registry_deploy = "bicep_registry_deploy")
load(":cloudflare.bzl", _cloudflare_pages_deploy = "cloudflare_pages_deploy")
load(":conan.bzl", _conan_deploy = "conan_deploy")
load(":cpan.bzl", _cpan_deploy = "cpan_deploy")
load(":crates.bzl", _crates_deploy = "crates_deploy")
load(":deployment.bzl", _DeployInfo = "DeployInfo", _VALID_DEPLOY_BUILD_MODES = "VALID_DEPLOY_BUILD_MODES", _deployment = "deployment")
load(":github.bzl", _github_deploy = "github_deploy")
load(":hackage.bzl", _hackage_deploy = "hackage_deploy")
load(":helm.bzl", _helm_chart_deploy = "helm_chart_deploy")
load(":hex.bzl", _hex_deploy = "hex_deploy")
load(":homebrew.bzl", _homebrew_tap_deploy = "homebrew_tap_deploy")
load(":image.bzl", _oci_image_from_binary = "oci_image_from_binary")
load(":image_checks.bzl", _oci_image = "oci_image")
load(":linux_package.bzl", _linux_package_deploy = "linux_package_deploy")
load(":luarocks.bzl", _luarocks_deploy = "luarocks_deploy")
load(":maven.bzl", _maven_deploy = "maven_deploy")
load(":native_runtime.bzl", _NativeRuntimeInfo = "NativeRuntimeInfo", _native_runtime = "native_runtime")
load(":npm.bzl", _npm_deploy = "npm_deploy")
load(":nuget.bzl", _nuget_deploy = "nuget_deploy")
load(":oci.bzl", _oci_deploy = "oci_deploy")
load(":octopus.bzl", _octopus_deploy = "octopus_deploy")
load(":opam.bzl", _opam_deploy = "opam_deploy")
load(":packagist.bzl", _packagist_deploy = "packagist_deploy")
load(":powershell_gallery.bzl", _powershell_gallery_deploy = "powershell_gallery_deploy")
load(":pub.bzl", _pub_deploy = "pub_deploy")
load(":pypi.bzl", _pypi_deploy = "pypi_deploy")
load(":resources.bzl", _resources = "resources")
load(":rubygems.bzl", _rubygems_deploy = "rubygems_deploy")

visibility(["//deploy"])

DeployInfo = _DeployInfo
NativeRuntimeInfo = _NativeRuntimeInfo
VALID_DEPLOY_BUILD_MODES = _VALID_DEPLOY_BUILD_MODES
ansible_galaxy_deploy = _ansible_galaxy_deploy
archive_deploy = _archive_deploy
bicep_registry_deploy = _bicep_registry_deploy
cloudflare_pages_deploy = _cloudflare_pages_deploy
consumer_archive = _consumer_archive
conan_deploy = _conan_deploy
cpan_deploy = _cpan_deploy
crates_deploy = _crates_deploy
deployment = _deployment
native_runtime = _native_runtime
resources = _resources
github_deploy = _github_deploy
hackage_deploy = _hackage_deploy
helm_chart_deploy = _helm_chart_deploy
hex_deploy = _hex_deploy
homebrew_tap_deploy = _homebrew_tap_deploy
linux_package_deploy = _linux_package_deploy
luarocks_deploy = _luarocks_deploy
maven_deploy = _maven_deploy
npm_deploy = _npm_deploy
opam_deploy = _opam_deploy
nuget_deploy = _nuget_deploy
oci_deploy = _oci_deploy
oci_image_from_binary = _oci_image_from_binary
oci_image = _oci_image
octopus_deploy = _octopus_deploy
packagist_deploy = _packagist_deploy
powershell_gallery_deploy = _powershell_gallery_deploy
pub_deploy = _pub_deploy
pypi_deploy = _pypi_deploy
rubygems_deploy = _rubygems_deploy
