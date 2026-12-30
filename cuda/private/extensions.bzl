"""The module extension that declares the CUDA Toolkit."""

load("@rules_cuda//cuda:platform_alias_extension.bzl", "platform_alias_repo")
load("@rules_cuda//cuda/private:component.bzl", "cuda_component")
load("@rules_cuda//cuda/private:repositories.bzl", "cuda_toolkit")
load("//core:license.bzl", "accepted_ids", "unaccepted")
load("//core/modules:cuda.bzl", "CUDA_PLATFORMS")
load("//cuda/private:license.bzl", "cuda_license_state", "cuda_unaccepted")

visibility(["//cuda/tests"])

_LICENSE = "cuda-eula"

def cuda_license_error(ids):
    """Returns the error for an unaccepted CUDA Toolkit EULA, or an empty string when the root module accepts it."""
    if _LICENSE in ids:
        return ""
    return unaccepted("dx_cuda", "CUDA Toolkit EULA", "https://docs.nvidia.com/cuda/eula/index.html", _LICENSE)

def cuda_component_repo_name(component, platform, version):
    """Returns the repo name of a pinned component, the same for the real repo and the license stub."""
    return "cuda_{}_{}_{}".format(component, platform.replace("-", "_"), version.replace(".", "_"))

def cuda_component_repo(name, license_error, **kwargs):
    """Declares a component repo, or the stub that fails its fetch when the license is unaccepted."""
    if license_error:
        cuda_unaccepted(name = name, error = license_error)
    else:
        cuda_component(name = name, **kwargs)

def _impl(module_ctx):
    pins = json.decode(module_ctx.read(Label("//cuda:pins.json")))
    version = pins["version"]
    version_label = version.replace(".", "_")
    license_error = cuda_license_error(accepted_ids(module_ctx))
    cuda_license_state(name = "dx_cuda_license", accepted = not license_error)

    repos = {}
    for cell, cell_pins in pins["cells"].items():
        platform = CUDA_PLATFORMS[cell]
        for component, pin in cell_pins["components"].items():
            repo = cuda_component_repo_name(component, platform, version)
            cuda_component_repo(
                name = repo,
                license_error = license_error,
                component_name = component,
                urls = pin["urls"],
                sha256 = pin["sha256"],
                strip_prefix = pin["strip_prefix"],
                version = pin["version"],
                toolkit_version = version,
            )
            repos.setdefault(component, {})[platform] = repo

    components = {}
    for component, platform_repos in repos.items():
        name = "cuda_{}_{}".format(component, version_label)
        platform_alias_repo(
            name = name,
            component_name = component,
            platform_repos = platform_repos,
        )
        components[component] = "@" + name

    toolchain_name = "dx_cuda_toolchain"
    cuda_toolkit(
        name = toolchain_name,
        components_mapping = components,
        msvc_launcher = Label("@dx_prebuilt//dx:capture"),
        msvc_launcher_args = ["capture", "--expand-bazel", "--"],
        version = version,
    )
    cuda_toolkit(
        name = "cuda",
        toolchain_components = {version: sorted(components)},
        toolchain_repositories = {version: "@" + toolchain_name},
        version = version,
    )
    return module_ctx.extension_metadata(reproducible = True)

cuda = module_extension(
    implementation = _impl,
    doc = "Declares the pinned CUDA Toolkit components, the toolkit repo `cuda` and the `dx_cuda_toolchain` toolkit that `@dx_toolchains//cuda` registers, from cuda/pins.json.",
)
