use std::ffi::OsStr;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The tool type.
pub enum Tool {
    /// The android ops case.
    AndroidOps,
    /// The ansible lock case.
    AnsibleLock,
    /// The api spec preflight case.
    ApiSpecPreflight,
    #[cfg(not(windows))]
    /// The appimage file case.
    AppimageFile,
    #[cfg(not(windows))]
    /// The appimage packer case.
    AppimagePacker,
    #[cfg(not(windows))]
    /// The apple ops case.
    AppleOps,
    /// The apple post action case.
    ApplePostAction,
    /// The archiver case.
    Archiver,
    /// The avro extract case.
    AvroExtract,
    /// The beam extract case.
    BeamExtract,
    /// The bicep lock case.
    BicepLock,
    /// The buf diff case.
    BufDiff,
    /// The capnpc rust dx case.
    CapnpcRustDx,
    /// The capture case.
    Capture,
    /// The cc extract case.
    CcExtract,
    /// The cloudflare verify case.
    CloudflareVerify,
    /// The codegen shard writer case.
    CodegenShardWriter,
    /// The collect native case.
    CollectNative,
    /// The compile check case.
    CompileCheck,
    /// The component extract case.
    ComponentExtract,
    /// The csharp lock case.
    CsharpLock,
    /// The dextract case.
    DExtract,
    /// The dlock case.
    DLock,
    /// The dart doc case.
    DartDoc,
    /// The dart extract case.
    DartExtract,
    /// The dart lock case.
    DartLock,
    /// The deploy tool case.
    DeployTool,
    /// The dotnet extract case.
    DotnetExtract,
    /// The elixir lock case.
    ElixirLock,
    /// The env shard writer case.
    EnvShardWriter,
    /// The fortran extract case.
    FortranExtract,
    /// The fortran lock case.
    FortranLock,
    /// The ghc musl case.
    GhcMusl,
    /// The go extract case.
    GoExtract,
    /// The hasher case.
    Hasher,
    /// The haskell extract case.
    HaskellExtract,
    /// The haskell lock case.
    HaskellLock,
    /// The java lock case.
    JavaLock,
    /// The julia extract case.
    JuliaExtract,
    /// The jvm convert case.
    JvmConvert,
    /// The lock merge case.
    LockMerge,
    /// The lsp check case.
    LspCheck,
    /// The lua extract case.
    LuaExtract,
    /// The lua lock case.
    LuaLock,
    /// The markdown case.
    Markdown,
    /// The notebook case.
    Notebook,
    /// The npm packer case.
    NpmPacker,
    /// The oapi codegen case.
    OapiCodegen,
    /// The ocaml cc driver case.
    OcamlCcDriver,
    /// The ocaml dune case.
    OcamlDune,
    /// The ocaml extract case.
    OcamlExtract,
    /// The ocaml lock case.
    OcamlLock,
    /// The perl extract case.
    PerlExtract,
    /// The perl lock case.
    PerlLock,
    /// The php extract case.
    PhpExtract,
    /// The php lock case.
    PhpLock,
    /// The powershell extract case.
    PowershellExtract,
    /// The powershell lock case.
    PowershellLock,
    /// The protobuf extract case.
    ProtobufExtract,
    /// The python extract case.
    PythonExtract,
    /// The qt rust bridge case.
    QtRustBridge,
    /// The quality exec case.
    QualityExec,
    /// The quality parse case.
    QualityParse,
    /// The quality plan case.
    QualityPlan,
    /// The release tool case.
    ReleaseTool,
    /// The release tree case.
    ReleaseTree,
    /// The ruby extract case.
    RubyExtract,
    /// The ruby lock case.
    RubyLock,
    /// The runner case.
    Runner,
    /// The rust extract case.
    RustExtract,
    /// The site aggregate case.
    SiteAggregate,
    /// The site build case.
    SiteBuild,
    /// The site check case.
    SiteCheck,
    /// The size checker case.
    SizeChecker,
    /// The swift extract case.
    SwiftExtract,
    /// The swift lock case.
    SwiftLock,
    /// The symbols dsym case.
    SymbolsDsym,
    /// The symbols pdb case.
    SymbolsPdb,
    /// The symbols split case.
    SymbolsSplit,
    /// The terraform lock case.
    TerraformLock,
    /// The terraform preflight case.
    TerraformPreflight,
    /// The tool resolve case.
    ToolResolve,
    /// The typescript extract case.
    TypescriptExtract,
    /// The xml case.
    Xml,
    /// The zig extract case.
    ZigExtract,
    /// The zig lock case.
    ZigLock,
}

#[must_use]
/// Tool for.
#[inline]
pub fn tool_for(argv0: &OsStr) -> Option<Tool> {
    match Path::new(argv0).file_stem()?.to_str()? {
        "quality_runner" => Some(Tool::Runner),
        "quality_exec" => Some(Tool::QualityExec),
        "quality_parse" => Some(Tool::QualityParse),
        "quality_plan" => Some(Tool::QualityPlan),
        "quality_markdown" => Some(Tool::Markdown),
        "quality_notebook" => Some(Tool::Notebook),
        "quality_xml" => Some(Tool::Xml),
        "lsp_check" => Some(Tool::LspCheck),
        "collect_native" => Some(Tool::CollectNative),
        "env_shard_writer" => Some(Tool::EnvShardWriter),
        "codegen_shard_writer" => Some(Tool::CodegenShardWriter),
        "deploy_tool" => Some(Tool::DeployTool),
        "conda-ocaml-ar" | "conda-ocaml-as" | "conda-ocaml-cc" | "conda-ocaml-ld"
        | "conda-ocaml-mkdll" | "conda-ocaml-mkexe" | "conda-ocaml-ranlib" | "dx-ocaml-compile" => {
            Some(Tool::OcamlCcDriver)
        }
        #[cfg(not(windows))]
        "file" => Some(Tool::AppimageFile),
        "ghc" | "ghc-iserv" | "ghc-iserv-dyn" | "ghc-iserv-prof" | "ghc-pkg" | "haddock"
        | "hp2ps" | "hpc" | "hsc2hs" | "runghc" | "runhaskell" | "unlit" => Some(Tool::GhcMusl),
        _ => None,
    }
}

#[must_use]
/// Subcommand for.
#[inline]
pub fn subcommand_for(arg1: &OsStr) -> Option<Tool> {
    match arg1.to_str()? {
        "capture" => Some(Tool::Capture),
        "compile_check" => Some(Tool::CompileCheck),
        "release_tree" => Some(Tool::ReleaseTree),
        "api_spec_preflight" => Some(Tool::ApiSpecPreflight),
        "oapi_codegen" => Some(Tool::OapiCodegen),
        "archiver" => Some(Tool::Archiver),
        "hasher" => Some(Tool::Hasher),
        "size_checker" => Some(Tool::SizeChecker),
        "cloudflare_verify" => Some(Tool::CloudflareVerify),
        "npm_packer" => Some(Tool::NpmPacker),
        "release_tool" => Some(Tool::ReleaseTool),
        "capnpc_rust_dx" => Some(Tool::CapnpcRustDx),
        "avro_extract" => Some(Tool::AvroExtract),
        "d_extract" => Some(Tool::DExtract),
        "fortran_extract" => Some(Tool::FortranExtract),
        "lua_extract" => Some(Tool::LuaExtract),
        "perl_extract" => Some(Tool::PerlExtract),
        "zig_extract" => Some(Tool::ZigExtract),
        "android_ops" => Some(Tool::AndroidOps),
        #[cfg(not(windows))]
        "apple_ops" => Some(Tool::AppleOps),
        #[cfg(not(windows))]
        "appimage_packer" => Some(Tool::AppimagePacker),
        "qt_rust_bridge" => Some(Tool::QtRustBridge),
        "beam_extract" => Some(Tool::BeamExtract),
        "cc_extract" => Some(Tool::CcExtract),
        "component_extract" => Some(Tool::ComponentExtract),
        "dart_doc" => Some(Tool::DartDoc),
        "dart_extract" => Some(Tool::DartExtract),
        "dotnet_extract" => Some(Tool::DotnetExtract),
        "go_extract" => Some(Tool::GoExtract),
        "haskell_extract" => Some(Tool::HaskellExtract),
        "julia_extract" => Some(Tool::JuliaExtract),
        "ocaml_extract" => Some(Tool::OcamlExtract),
        "php_extract" => Some(Tool::PhpExtract),
        "powershell_extract" => Some(Tool::PowershellExtract),
        "protobuf_extract" => Some(Tool::ProtobufExtract),
        "python_extract" => Some(Tool::PythonExtract),
        "ruby_extract" => Some(Tool::RubyExtract),
        "rust_extract" => Some(Tool::RustExtract),
        "swift_extract" => Some(Tool::SwiftExtract),
        "typescript_extract" => Some(Tool::TypescriptExtract),
        "jvm_convert" => Some(Tool::JvmConvert),
        "site_aggregate" => Some(Tool::SiteAggregate),
        "site_build" => Some(Tool::SiteBuild),
        "site_check" => Some(Tool::SiteCheck),
        "buf_diff" => Some(Tool::BufDiff),
        "lock_merge" => Some(Tool::LockMerge),
        "lua_lock" => Some(Tool::LuaLock),
        "d_lock" => Some(Tool::DLock),
        "zig_lock" => Some(Tool::ZigLock),
        "bicep_lock" => Some(Tool::BicepLock),
        "terraform_lock" => Some(Tool::TerraformLock),
        "terraform_preflight" => Some(Tool::TerraformPreflight),
        "tool_resolve" => Some(Tool::ToolResolve),
        "ansible_lock" => Some(Tool::AnsibleLock),
        "elixir_lock" => Some(Tool::ElixirLock),
        "fortran_lock" => Some(Tool::FortranLock),
        "ocaml_lock" => Some(Tool::OcamlLock),
        "perl_lock" => Some(Tool::PerlLock),
        "php_lock" => Some(Tool::PhpLock),
        "powershell_lock" => Some(Tool::PowershellLock),
        "ruby_lock" => Some(Tool::RubyLock),
        "java_lock" => Some(Tool::JavaLock),
        "csharp_lock" => Some(Tool::CsharpLock),
        "dart_lock" => Some(Tool::DartLock),
        "haskell_lock" => Some(Tool::HaskellLock),
        "swift_lock" => Some(Tool::SwiftLock),
        "symbols_split" => Some(Tool::SymbolsSplit),
        "symbols_dsym" => Some(Tool::SymbolsDsym),
        "symbols_pdb" => Some(Tool::SymbolsPdb),
        "ocaml_dune" => Some(Tool::OcamlDune),
        "apple_post_action" => Some(Tool::ApplePostAction),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_pick_their_tool() {
        assert_eq!(tool_for(OsStr::new("quality_runner")), Some(Tool::Runner));
        assert_eq!(
            tool_for(OsStr::new("quality_exec")),
            Some(Tool::QualityExec)
        );
        assert_eq!(
            tool_for(OsStr::new("quality_parse.exe")),
            Some(Tool::QualityParse)
        );
        assert_eq!(
            tool_for(OsStr::new("quality_plan")),
            Some(Tool::QualityPlan)
        );
        assert_eq!(
            tool_for(OsStr::new("quality_markdown")),
            Some(Tool::Markdown)
        );
        assert_eq!(
            tool_for(OsStr::new("quality_notebook")),
            Some(Tool::Notebook)
        );
        assert_eq!(tool_for(OsStr::new("quality_xml.exe")), Some(Tool::Xml));
    }

    #[test]
    fn rule_helpers_pick_their_tool() {
        for (name, tool) in [
            ("lsp_check", Tool::LspCheck),
            ("collect_native", Tool::CollectNative),
            ("env_shard_writer.exe", Tool::EnvShardWriter),
            ("codegen_shard_writer", Tool::CodegenShardWriter),
            ("deploy_tool.exe", Tool::DeployTool),
            ("conda-ocaml-cc", Tool::OcamlCcDriver),
            ("x/bin/conda-ocaml-ranlib.exe", Tool::OcamlCcDriver),
            ("x/sys_cc/dx-ocaml-compile", Tool::OcamlCcDriver),
            ("x/musl_tools/ghc", Tool::GhcMusl),
            ("x/musl_tools/ghc-iserv-prof", Tool::GhcMusl),
            ("hsc2hs", Tool::GhcMusl),
            #[cfg(not(windows))]
            ("work/path/file", Tool::AppimageFile),
        ] {
            assert_eq!(tool_for(OsStr::new(name)), Some(tool), "{name}");
        }
    }

    #[test]
    fn exe_suffix_and_directories_are_ignored() {
        assert_eq!(
            tool_for(OsStr::new("quality_runner.exe")),
            Some(Tool::Runner)
        );
        assert_eq!(
            tool_for(OsStr::new(
                "bazel-out/k8-opt-exec/bin/external/dx_prebuilt/linux_x86_64/quality_notebook"
            )),
            Some(Tool::Notebook)
        );
    }

    #[test]
    fn other_names_run_dx() {
        for name in [
            "dx",
            "dx.exe",
            "/usr/local/bin/dx",
            "",
            "quality_runner_lib",
            "quality",
            "conda-ocaml",
            "conda-ocaml-strip",
            "ghc-9.10.3",
            "ghc-toolchain-bin",
        ] {
            assert_eq!(tool_for(OsStr::new(name)), None, "{name}");
        }
    }

    #[test]
    fn subcommands_pick_their_tool() {
        for (name, tool) in [
            ("capture", Tool::Capture),
            ("compile_check", Tool::CompileCheck),
            ("release_tree", Tool::ReleaseTree),
            ("api_spec_preflight", Tool::ApiSpecPreflight),
            ("oapi_codegen", Tool::OapiCodegen),
            ("archiver", Tool::Archiver),
            ("hasher", Tool::Hasher),
            ("size_checker", Tool::SizeChecker),
            ("cloudflare_verify", Tool::CloudflareVerify),
            ("npm_packer", Tool::NpmPacker),
            ("release_tool", Tool::ReleaseTool),
            ("capnpc_rust_dx", Tool::CapnpcRustDx),
            ("avro_extract", Tool::AvroExtract),
            ("d_extract", Tool::DExtract),
            ("fortran_extract", Tool::FortranExtract),
            ("lua_extract", Tool::LuaExtract),
            ("perl_extract", Tool::PerlExtract),
            ("zig_extract", Tool::ZigExtract),
            ("android_ops", Tool::AndroidOps),
            #[cfg(not(windows))]
            ("apple_ops", Tool::AppleOps),
            #[cfg(not(windows))]
            ("appimage_packer", Tool::AppimagePacker),
            ("qt_rust_bridge", Tool::QtRustBridge),
            ("beam_extract", Tool::BeamExtract),
            ("cc_extract", Tool::CcExtract),
            ("component_extract", Tool::ComponentExtract),
            ("dart_doc", Tool::DartDoc),
            ("dart_extract", Tool::DartExtract),
            ("dotnet_extract", Tool::DotnetExtract),
            ("go_extract", Tool::GoExtract),
            ("haskell_extract", Tool::HaskellExtract),
            ("julia_extract", Tool::JuliaExtract),
            ("ocaml_extract", Tool::OcamlExtract),
            ("php_extract", Tool::PhpExtract),
            ("powershell_extract", Tool::PowershellExtract),
            ("protobuf_extract", Tool::ProtobufExtract),
            ("python_extract", Tool::PythonExtract),
            ("ruby_extract", Tool::RubyExtract),
            ("rust_extract", Tool::RustExtract),
            ("swift_extract", Tool::SwiftExtract),
            ("typescript_extract", Tool::TypescriptExtract),
            ("jvm_convert", Tool::JvmConvert),
            ("site_aggregate", Tool::SiteAggregate),
            ("site_build", Tool::SiteBuild),
            ("site_check", Tool::SiteCheck),
            ("buf_diff", Tool::BufDiff),
            ("lock_merge", Tool::LockMerge),
            ("lua_lock", Tool::LuaLock),
            ("d_lock", Tool::DLock),
            ("zig_lock", Tool::ZigLock),
            ("bicep_lock", Tool::BicepLock),
            ("terraform_lock", Tool::TerraformLock),
            ("terraform_preflight", Tool::TerraformPreflight),
            ("tool_resolve", Tool::ToolResolve),
            ("ansible_lock", Tool::AnsibleLock),
            ("elixir_lock", Tool::ElixirLock),
            ("fortran_lock", Tool::FortranLock),
            ("ocaml_lock", Tool::OcamlLock),
            ("perl_lock", Tool::PerlLock),
            ("php_lock", Tool::PhpLock),
            ("powershell_lock", Tool::PowershellLock),
            ("ruby_lock", Tool::RubyLock),
            ("java_lock", Tool::JavaLock),
            ("csharp_lock", Tool::CsharpLock),
            ("dart_lock", Tool::DartLock),
            ("haskell_lock", Tool::HaskellLock),
            ("swift_lock", Tool::SwiftLock),
            ("symbols_split", Tool::SymbolsSplit),
            ("symbols_dsym", Tool::SymbolsDsym),
            ("symbols_pdb", Tool::SymbolsPdb),
            ("ocaml_dune", Tool::OcamlDune),
            ("apple_post_action", Tool::ApplePostAction),
        ] {
            assert_eq!(subcommand_for(OsStr::new(name)), Some(tool), "{name}");
        }
    }

    #[test]
    fn subcommands_have_no_alias_and_aliases_are_not_subcommands() {
        for name in [
            "capture",
            "compile_check",
            "release_tree",
            "capture.exe",
            "api_spec_preflight",
            "oapi_codegen",
            "archiver",
            "hasher",
            "release_tool",
            "capnpc_rust_dx",
            "avro_extract",
            "d_extract",
            "fortran_extract",
            "lua_extract",
            "perl_extract",
            "zig_extract",
            "android_ops",
            "apple_ops",
            "appimage_packer",
            "qt_rust_bridge",
            "beam_extract",
            "cc_extract",
            "component_extract",
            "dart_doc",
            "dart_extract",
            "dotnet_extract",
            "go_extract",
            "haskell_extract",
            "julia_extract",
            "ocaml_extract",
            "php_extract",
            "powershell_extract",
            "protobuf_extract",
            "python_extract",
            "ruby_extract",
            "rust_extract",
            "swift_extract",
            "typescript_extract",
            "jvm_convert",
            "site_aggregate",
            "site_build",
            "site_check",
            "buf_diff",
            "lock_merge",
            "lua_lock",
            "d_lock",
            "zig_lock",
            "bicep_lock",
            "terraform_lock",
            "terraform_preflight",
            "tool_resolve",
            "ansible_lock",
            "elixir_lock",
            "fortran_lock",
            "ocaml_lock",
            "perl_lock",
            "php_lock",
            "powershell_lock",
            "ruby_lock",
            "java_lock",
            "csharp_lock",
            "dart_lock",
            "haskell_lock",
            "swift_lock",
            "diff",
            "symbols_split",
            "symbols_dsym",
            "symbols_pdb",
            "ocaml_dune",
            "apple_post_action",
        ] {
            assert_eq!(tool_for(OsStr::new(name)), None, "{name}");
        }
        for name in [
            "quality_runner",
            "deploy_tool",
            "conda-ocaml-cc",
            "file",
            "capture.exe",
            "test",
            "check",
            "",
            "--help",
        ] {
            assert_eq!(subcommand_for(OsStr::new(name)), None, "{name}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn every_hub_subcommand_is_a_dx_subcommand() {
        let key = dx_testing::env_text("DX_HUB_TARGETS");
        let path = dx_testing::rlocation(key.trim()).expect("dx_hub_targets.txt is a runfile");
        let text = dx_testing::read_text(&path);
        let names: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        assert!(!names.is_empty(), "dx_hub_targets.txt names no subcommand");
        let unknown: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| subcommand_for(OsStr::new(name)).is_none())
            .collect();
        assert_eq!(unknown, Vec::<&str>::new(), "dx runs no such subcommand");
    }
}
