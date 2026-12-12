use std::ffi::OsStr;
use std::path::Path;

use dx_path::host::Os;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    AndroidOps,
    AnsibleLock,
    ApiSpecPreflight,
    AppimageFile,
    AppimagePacker,
    AppleOps,
    ApplePostAction,
    Archiver,
    AvroExtract,
    BeamExtract,
    BicepLock,
    BufDiff,
    CapnpcRustDx,
    Capture,
    CcExtract,
    CloudflareVerify,
    CodegenShardWriter,
    CollectNative,
    CompileCheck,
    ComponentExtract,
    CsharpLock,
    DExtract,
    DLock,
    DartDoc,
    DartExtract,
    DartLock,
    DeployTool,
    DotnetExtract,
    ElixirLock,
    EnvShardWriter,
    FortranExtract,
    FortranLock,
    GhcMusl,
    GoExtract,
    Hasher,
    HaskellExtract,
    HaskellLock,
    JavaLock,
    JuliaExtract,
    JvmConvert,
    LockCheck,
    LockMerge,
    LspCheck,
    LuaExtract,
    LuaLock,
    Markdown,
    MsvcLib,
    Notebook,
    NpmPacker,
    OapiCodegen,
    OcamlCcDriver,
    OcamlDune,
    OcamlExtract,
    OcamlLock,
    PerlExtract,
    PerlLock,
    PhpExtract,
    PhpLock,
    PowershellExtract,
    PowershellLock,
    ProtobufExtract,
    PythonExtract,
    QtRustBridge,
    QualityExec,
    QualityParse,
    QualityPlan,
    ReleaseTool,
    ReleaseTree,
    RubyExtract,
    RubyLock,
    Runner,
    RustExtract,
    SiteAggregate,
    SiteBuild,
    SiteCheck,
    SizeChecker,
    SwiftExtract,
    SwiftLock,
    SymbolsDsym,
    SymbolsPdb,
    SymbolsSplit,
    TerraformLock,
    TerraformPreflight,
    ToolResolve,
    TypescriptExtract,
    Xml,
    ZigExtract,
    ZigLock,
}

const ALL: &[Os] = &[Os::Linux, Os::Macos, Os::Windows];
const UNIX: &[Os] = &[Os::Linux, Os::Macos];

type Table = &'static [(&'static str, Tool, &'static [Os])];

const TOOLS: Table = &[
    ("quality_runner", Tool::Runner, ALL),
    ("quality_exec", Tool::QualityExec, ALL),
    ("quality_parse", Tool::QualityParse, ALL),
    ("quality_plan", Tool::QualityPlan, ALL),
    ("quality_markdown", Tool::Markdown, ALL),
    ("quality_notebook", Tool::Notebook, ALL),
    ("quality_xml", Tool::Xml, ALL),
    ("lsp_check", Tool::LspCheck, ALL),
    ("collect_native", Tool::CollectNative, ALL),
    ("env_shard_writer", Tool::EnvShardWriter, ALL),
    ("codegen_shard_writer", Tool::CodegenShardWriter, ALL),
    ("deploy_tool", Tool::DeployTool, ALL),
    ("conda-ocaml-ar", Tool::OcamlCcDriver, ALL),
    ("conda-ocaml-as", Tool::OcamlCcDriver, ALL),
    ("conda-ocaml-cc", Tool::OcamlCcDriver, ALL),
    ("conda-ocaml-ld", Tool::OcamlCcDriver, ALL),
    ("conda-ocaml-mkdll", Tool::OcamlCcDriver, ALL),
    ("conda-ocaml-mkexe", Tool::OcamlCcDriver, ALL),
    ("conda-ocaml-ranlib", Tool::OcamlCcDriver, ALL),
    ("dx-ocaml-compile", Tool::OcamlCcDriver, ALL),
    ("file", Tool::AppimageFile, UNIX),
    ("msvc_lib", Tool::MsvcLib, ALL),
    ("ghc", Tool::GhcMusl, ALL),
    ("ghc-iserv", Tool::GhcMusl, ALL),
    ("ghc-iserv-dyn", Tool::GhcMusl, ALL),
    ("ghc-iserv-prof", Tool::GhcMusl, ALL),
    ("ghc-pkg", Tool::GhcMusl, ALL),
    ("haddock", Tool::GhcMusl, ALL),
    ("hp2ps", Tool::GhcMusl, ALL),
    ("hpc", Tool::GhcMusl, ALL),
    ("hsc2hs", Tool::GhcMusl, ALL),
    ("runghc", Tool::GhcMusl, ALL),
    ("runhaskell", Tool::GhcMusl, ALL),
    ("unlit", Tool::GhcMusl, ALL),
];

const SUBCOMMANDS: Table = &[
    ("capture", Tool::Capture, ALL),
    ("compile_check", Tool::CompileCheck, ALL),
    ("release_tree", Tool::ReleaseTree, ALL),
    ("api_spec_preflight", Tool::ApiSpecPreflight, ALL),
    ("oapi_codegen", Tool::OapiCodegen, ALL),
    ("archiver", Tool::Archiver, ALL),
    ("hasher", Tool::Hasher, ALL),
    ("size_checker", Tool::SizeChecker, ALL),
    ("cloudflare_verify", Tool::CloudflareVerify, ALL),
    ("npm_packer", Tool::NpmPacker, ALL),
    ("release_tool", Tool::ReleaseTool, ALL),
    ("capnpc_rust_dx", Tool::CapnpcRustDx, ALL),
    ("avro_extract", Tool::AvroExtract, ALL),
    ("d_extract", Tool::DExtract, ALL),
    ("fortran_extract", Tool::FortranExtract, ALL),
    ("lua_extract", Tool::LuaExtract, ALL),
    ("perl_extract", Tool::PerlExtract, ALL),
    ("zig_extract", Tool::ZigExtract, ALL),
    ("android_ops", Tool::AndroidOps, ALL),
    ("apple_ops", Tool::AppleOps, UNIX),
    ("appimage_packer", Tool::AppimagePacker, UNIX),
    ("qt_rust_bridge", Tool::QtRustBridge, ALL),
    ("beam_extract", Tool::BeamExtract, ALL),
    ("cc_extract", Tool::CcExtract, ALL),
    ("component_extract", Tool::ComponentExtract, ALL),
    ("dart_doc", Tool::DartDoc, ALL),
    ("dart_extract", Tool::DartExtract, ALL),
    ("dotnet_extract", Tool::DotnetExtract, ALL),
    ("go_extract", Tool::GoExtract, ALL),
    ("haskell_extract", Tool::HaskellExtract, ALL),
    ("julia_extract", Tool::JuliaExtract, ALL),
    ("ocaml_extract", Tool::OcamlExtract, ALL),
    ("php_extract", Tool::PhpExtract, ALL),
    ("powershell_extract", Tool::PowershellExtract, ALL),
    ("protobuf_extract", Tool::ProtobufExtract, ALL),
    ("python_extract", Tool::PythonExtract, ALL),
    ("ruby_extract", Tool::RubyExtract, ALL),
    ("rust_extract", Tool::RustExtract, ALL),
    ("swift_extract", Tool::SwiftExtract, ALL),
    ("typescript_extract", Tool::TypescriptExtract, ALL),
    ("jvm_convert", Tool::JvmConvert, ALL),
    ("site_aggregate", Tool::SiteAggregate, ALL),
    ("site_build", Tool::SiteBuild, ALL),
    ("site_check", Tool::SiteCheck, ALL),
    ("buf_diff", Tool::BufDiff, ALL),
    ("lock_check", Tool::LockCheck, ALL),
    ("lock_merge", Tool::LockMerge, ALL),
    ("lua_lock", Tool::LuaLock, ALL),
    ("d_lock", Tool::DLock, ALL),
    ("zig_lock", Tool::ZigLock, ALL),
    ("bicep_lock", Tool::BicepLock, ALL),
    ("terraform_lock", Tool::TerraformLock, ALL),
    ("terraform_preflight", Tool::TerraformPreflight, ALL),
    ("tool_resolve", Tool::ToolResolve, ALL),
    ("ansible_lock", Tool::AnsibleLock, ALL),
    ("elixir_lock", Tool::ElixirLock, ALL),
    ("fortran_lock", Tool::FortranLock, ALL),
    ("ocaml_lock", Tool::OcamlLock, ALL),
    ("perl_lock", Tool::PerlLock, ALL),
    ("php_lock", Tool::PhpLock, ALL),
    ("powershell_lock", Tool::PowershellLock, ALL),
    ("ruby_lock", Tool::RubyLock, ALL),
    ("java_lock", Tool::JavaLock, ALL),
    ("csharp_lock", Tool::CsharpLock, ALL),
    ("dart_lock", Tool::DartLock, ALL),
    ("haskell_lock", Tool::HaskellLock, ALL),
    ("swift_lock", Tool::SwiftLock, ALL),
    ("symbols_split", Tool::SymbolsSplit, ALL),
    ("symbols_dsym", Tool::SymbolsDsym, ALL),
    ("symbols_pdb", Tool::SymbolsPdb, ALL),
    ("ocaml_dune", Tool::OcamlDune, ALL),
    ("apple_post_action", Tool::ApplePostAction, ALL),
];

fn lookup(table: Table, os: Os, name: &str) -> Option<Tool> {
    table
        .iter()
        .find(|(known, _, oses)| *known == name && oses.contains(&os))
        .map(|&(_, tool, _)| tool)
}

#[must_use]
#[inline]
pub fn tool_for(os: Os, argv0: &OsStr) -> Option<Tool> {
    lookup(TOOLS, os, Path::new(argv0).file_stem()?.to_str()?)
}

#[must_use]
#[inline]
pub fn subcommand_for(os: Os, arg1: &OsStr) -> Option<Tool> {
    lookup(SUBCOMMANDS, os, arg1.to_str()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_pick_their_tool() {
        for os in ALL {
            assert_eq!(
                tool_for(*os, OsStr::new("quality_runner")),
                Some(Tool::Runner)
            );
            assert_eq!(
                tool_for(*os, OsStr::new("quality_parse.exe")),
                Some(Tool::QualityParse)
            );
            assert_eq!(
                tool_for(*os, OsStr::new("quality_xml.exe")),
                Some(Tool::Xml)
            );
            assert_eq!(
                tool_for(*os, OsStr::new("x/bin/msvc_lib.exe")),
                Some(Tool::MsvcLib)
            );
            assert_eq!(
                tool_for(*os, OsStr::new("x/sys_cc/dx-ocaml-compile")),
                Some(Tool::OcamlCcDriver)
            );
            assert_eq!(
                tool_for(*os, OsStr::new("x/musl_tools/ghc-iserv-prof")),
                Some(Tool::GhcMusl)
            );
        }
    }

    #[test]
    fn every_tool_row_resolves_on_exactly_its_oses() {
        for (name, tool, oses) in TOOLS {
            for os in ALL {
                let expected = oses.contains(os).then_some(*tool);
                assert_eq!(tool_for(*os, OsStr::new(name)), expected, "{name} {os:?}");
            }
        }
    }

    #[test]
    fn every_subcommand_row_resolves_on_exactly_its_oses() {
        for (name, tool, oses) in SUBCOMMANDS {
            for os in ALL {
                let expected = oses.contains(os).then_some(*tool);
                assert_eq!(
                    subcommand_for(*os, OsStr::new(name)),
                    expected,
                    "{name} {os:?}"
                );
            }
        }
    }

    #[test]
    fn appimage_and_apple_tools_are_unix_only() {
        for (name, tool, oses) in TOOLS.iter().chain(SUBCOMMANDS) {
            let unix_only = matches!(
                tool,
                Tool::AppimageFile | Tool::AppimagePacker | Tool::AppleOps
            );
            assert_eq!(*oses == UNIX, unix_only, "{name}");
            assert!(*oses == UNIX || *oses == ALL, "{name}");
        }
        for os in ALL {
            let expected = UNIX.contains(os);
            assert_eq!(
                tool_for(*os, OsStr::new("work/path/file")).is_some(),
                expected
            );
            assert_eq!(
                subcommand_for(*os, OsStr::new("apple_ops")).is_some(),
                expected
            );
        }
    }

    #[test]
    fn exe_suffix_and_directories_are_ignored() {
        for os in ALL {
            assert_eq!(
                tool_for(*os, OsStr::new("quality_runner.exe")),
                Some(Tool::Runner)
            );
            assert_eq!(
                tool_for(
                    *os,
                    OsStr::new(
                        "bazel-out/k8-opt-exec/bin/external/dx_prebuilt/linux_x86_64/quality_notebook"
                    )
                ),
                Some(Tool::Notebook)
            );
        }
    }

    #[test]
    fn other_names_run_dx() {
        for os in ALL {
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
                assert_eq!(tool_for(*os, OsStr::new(name)), None, "{name}");
            }
        }
    }

    #[test]
    fn subcommands_and_tool_names_do_not_overlap() {
        for os in ALL {
            for (name, _, _) in SUBCOMMANDS {
                assert_eq!(tool_for(*os, OsStr::new(name)), None, "{name}");
            }
            for (name, _, _) in TOOLS {
                assert_eq!(subcommand_for(*os, OsStr::new(name)), None, "{name}");
            }
            for name in ["diff", "capture.exe", "test", "check", "", "--help"] {
                assert_eq!(subcommand_for(*os, OsStr::new(name)), None, "{name}");
            }
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn every_hub_subcommand_is_a_dx_subcommand() {
        let key = dx_testing::env_text("DX_HUB_TARGETS");
        let path = dx_testing::rlocation(key.trim()).expect("dx_hub_targets.txt is a runfile");
        let text = dx_testing::read(&path);
        let names: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        assert!(!names.is_empty(), "dx_hub_targets.txt names no subcommand");
        let unknown: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| subcommand_for(Os::host(), OsStr::new(name)).is_none())
            .collect();
        assert_eq!(unknown, Vec::<&str>::new(), "dx runs no such subcommand");
    }
}
