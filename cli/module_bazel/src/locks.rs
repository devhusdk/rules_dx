use crate::parse::{extension_arg, literal, required};
use crate::types::{
    AnsibleCollections, AptLock, BicepLock, Call, CargoHub, ComposerLock, CpanInstall, DenoLock,
    DubLock, FpmLock, GoModFile, GoRepoName, GoWorkFile, HaskellPackages, JuliaManifest,
    LuaRocksLock, MixLock, ModuleError, NpmLock, NugetLock, OpamPackages, PowerShellLock, PubLock,
    RubyLock, SwiftPmLock, TerraformLock, UvProject, Value, ZigLock,
};
use crate::{
    APT_MODULE, DART_MODULE, DX_PUB_TOOLS_EXTENSION, DX_PUB_TOOLS_PACKAGE, DX_UV_EXTENSIONS,
    FLUTTER_MODULE, GAZELLE_MODULE, JS_MODULE, JULIA_MODULE, ModuleFile, PY_MODULE, RS_MODULE,
    RUBY_MODULE,
};

impl ModuleFile {
    #[inline]
    pub fn ansible_collections(&self) -> Result<Vec<AnsibleCollections<'_>>, ModuleError> {
        const TAG: &str = "ansible.lock";
        let own = self.tags_of("//ansible:extensions.bzl", "ansible", "lock");
        self.tags(RUBY_MODULE, "ansible:extensions.bzl", "ansible", "lock")
            .chain(own)
            .map(|call| {
                Ok(AnsibleCollections {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn apt_locks(&self) -> Result<Vec<AptLock<'_>>, ModuleError> {
        const TAG: &str = "apt.ubuntu";
        let mut out = Vec::new();
        for call in self.tags(APT_MODULE, "apt:extensions.bzl", "apt", "ubuntu") {
            if let Some(lock) = literal(call, TAG, "lockfile")? {
                out.push(AptLock {
                    line: call.line,
                    lock,
                    name: required(call, TAG, "name")?,
                });
            }
        }
        Ok(out)
    }

    #[inline]
    pub fn bicep_locks(&self) -> Result<Vec<BicepLock<'_>>, ModuleError> {
        const TAG: &str = "bicep.lock";
        let own = self.tags_of("//bicep:extensions.bzl", "bicep", "lock");
        self.tags(RUBY_MODULE, "bicep:extensions.bzl", "bicep", "lock")
            .chain(own)
            .map(|call| {
                Ok(BicepLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn terraform_locks(&self) -> Result<Vec<TerraformLock<'_>>, ModuleError> {
        const TAG: &str = "terraform.lock";
        self.dx_tags("terraform", "terraform", "lock")
            .map(|call| {
                Ok(TerraformLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn deno_locks(&self) -> Result<Vec<DenoLock<'_>>, ModuleError> {
        const TAG: &str = "javascript:extensions.bzl deno lock";
        self.dx_tags("javascript", "deno", "lock")
            .map(|call| {
                Ok(DenoLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn composer_locks(&self) -> Result<Vec<ComposerLock<'_>>, ModuleError> {
        const TAG: &str = "php:extensions.bzl composer lock";
        self.dx_tags("php", "composer", "lock")
            .map(|call| {
                Ok(ComposerLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn cpan_installs(&self) -> Result<Vec<CpanInstall<'_>>, ModuleError> {
        const TAG: &str = "cpan.lock";
        self.dx_tags("perl", "cpan", "lock")
            .map(|call| {
                Ok(CpanInstall {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn dub_locks(&self) -> Result<Vec<DubLock<'_>>, ModuleError> {
        const TAG: &str = "dub.lock";
        let own = self.tags_of("//d:extensions.bzl", "dub", "lock");
        self.tags(RUBY_MODULE, "d:extensions.bzl", "dub", "lock")
            .chain(own)
            .map(|call| {
                Ok(DubLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn fpm_locks(&self) -> Result<Vec<FpmLock<'_>>, ModuleError> {
        const TAG: &str = "fpm.lock";
        let own = self.tags_of("//fortran:extensions.bzl", "fpm", "lock");
        self.tags(RUBY_MODULE, "fortran:extensions.bzl", "fpm", "lock")
            .chain(own)
            .map(|call| {
                Ok(FpmLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn go_deps_files(&self) -> Result<Vec<GoModFile<'_>>, ModuleError> {
        const TAG: &str = "go_deps.from_file";
        let mut out = Vec::new();
        for call in self.go_deps_tags("from_file") {
            if let Some(go_mod) = literal(call, TAG, "go_mod")? {
                out.push(GoModFile {
                    go_mod,
                    isolated: self.isolated_binding(call),
                    line: call.line,
                });
            }
        }
        Ok(out)
    }

    #[inline]
    pub fn go_work_files(&self) -> Result<Vec<GoWorkFile<'_>>, ModuleError> {
        let mut out = Vec::new();
        for call in self.go_deps_tags("from_file") {
            if let Some(go_work) = literal(call, "go_deps.from_file", "go_work")? {
                out.push(GoWorkFile {
                    go_work,
                    isolated: self.isolated_binding(call),
                    line: call.line,
                });
            }
        }
        Ok(out)
    }

    #[inline]
    pub fn go_deps_env(&self) -> Result<Vec<(&str, Option<&str>)>, ModuleError> {
        fn text(value: &Value) -> Option<&str> {
            value.as_str_literal().map(|literal| literal.value.as_str())
        }
        let mut out = Vec::new();
        for call in self.go_deps_tags("config") {
            let computed = || ModuleError::ComputedHub {
                line: call.line,
                tag: "go_deps.config",
            };
            if call.unpacked {
                return Err(computed());
            }
            if let Some(value) = call.arg("go_env") {
                for entry in value.as_dict().ok_or_else(computed)? {
                    let name = text(&entry.0).ok_or_else(computed)?;
                    out.push((name, Some(text(&entry.1).ok_or_else(computed)?)));
                }
            }
            if let Some(value) = call.arg("go_env_inherit") {
                for name in value.as_list().ok_or_else(computed)? {
                    out.push((text(name).ok_or_else(computed)?, None));
                }
            }
        }
        Ok(out)
    }

    #[inline]
    pub fn go_deps_repo_names(&self) -> Result<Vec<GoRepoName<'_>>, ModuleError> {
        const TAG: &str = "go_deps.module_override";
        let mut out = Vec::new();
        for call in self.go_deps_tags("module_override") {
            if let Some(name) = literal(call, TAG, "repo_name")? {
                out.push(GoRepoName {
                    isolated: self.isolated_binding(call),
                    name,
                    path: required(call, TAG, "path")?,
                });
            }
        }
        Ok(out)
    }

    fn go_deps_tags<'file>(&'file self, tag: &'file str) -> impl Iterator<Item = &'file Call> {
        self.tags(GAZELLE_MODULE, ":extensions.bzl", "go_deps", tag)
            .chain(self.dx_tags("go", "go_deps", tag))
    }

    #[inline]
    pub fn haskell_packages(&self) -> Result<Vec<HaskellPackages<'_>>, ModuleError> {
        const TAG: &str = "cabal.lock";
        let own = self.tags_of("//haskell:extensions.bzl", "cabal", "lock");
        self.tags(RUBY_MODULE, "haskell:extensions.bzl", "cabal", "lock")
            .chain(own)
            .map(|call| {
                Ok(HaskellPackages {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn julia_manifests(&self) -> Result<Vec<JuliaManifest<'_>>, ModuleError> {
        const TAG: &str = "julia_pkg.from_manifest";
        self.tags(
            JULIA_MODULE,
            "julia/pkg:extensions.bzl",
            "pkg",
            "from_manifest",
        )
        .chain(self.dx_tags("julia", "julia_pkg", "from_manifest"))
        .map(|call| {
            Ok(JuliaManifest {
                line: call.line,
                lockfile: required(call, TAG, "lockfile")?,
                name: required(call, TAG, "name")?,
            })
        })
        .collect()
    }

    #[inline]
    pub fn luarocks_locks(&self) -> Result<Vec<LuaRocksLock<'_>>, ModuleError> {
        const TAG: &str = "luarocks.lock";
        self.dx_tags("lua", "luarocks", "lock")
            .map(|call| {
                Ok(LuaRocksLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn mix_locks(&self) -> Result<Vec<MixLock<'_>>, ModuleError> {
        const TAG: &str = "hex.lock";
        let external = self.tags(RUBY_MODULE, "elixir:extensions.bzl", "hex", "lock");
        let own = self.tags_of("//elixir:extensions.bzl", "hex", "lock");
        external
            .chain(own)
            .map(|call| {
                Ok(MixLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn npm_imports(&self) -> Result<Vec<&str>, ModuleError> {
        self.npm_tags("npm_import")
            .map(|call| required(call, "npm.npm_import", "name"))
            .collect()
    }

    fn npm_tags<'file>(&'file self, tag: &'file str) -> impl Iterator<Item = &'file Call> {
        self.tags(JS_MODULE, "npm:extensions.bzl", "npm", tag)
            .chain(self.dx_tags("javascript", "npm", tag))
    }

    #[inline]
    pub fn npm_translate_locks(&self) -> Result<Vec<NpmLock<'_>>, ModuleError> {
        const TAG: &str = "npm.npm_translate_lock";
        self.npm_tags("npm_translate_lock")
            .map(|call| {
                Ok(NpmLock {
                    line: call.line,
                    name: required(call, TAG, "name")?,
                    pnpm_lock: literal(call, TAG, "pnpm_lock")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn nuget_locks(&self) -> Result<Vec<NugetLock<'_>>, ModuleError> {
        const TAG: &str = "nuget.lock";
        let own = self.tags_of("//csharp:extensions.bzl", "nuget", "lock");
        self.tags(RUBY_MODULE, "csharp:extensions.bzl", "nuget", "lock")
            .chain(own)
            .map(|call| {
                Ok(NugetLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn opam_packages(&self) -> Result<Vec<OpamPackages<'_>>, ModuleError> {
        const TAG: &str = "opam.lock";
        let own = self.tags_of("//ocaml:extensions.bzl", "opam", "lock");
        self.tags(RUBY_MODULE, "ocaml:extensions.bzl", "opam", "lock")
            .chain(own)
            .map(|call| {
                Ok(OpamPackages {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn powershell_locks(&self) -> Result<Vec<PowerShellLock<'_>>, ModuleError> {
        const TAG: &str = "powershell.lock";
        self.dx_tags("powershell", "powershell", "lock")
            .map(|call| {
                Ok(PowerShellLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn pub_locks(&self) -> Result<Vec<PubLock<'_>>, ModuleError> {
        let dart = self
            .tags(DART_MODULE, "dart/pub:extensions.bzl", "pub", "from_lock")
            .map(|call| ("pub.from_lock", call));
        let flutter_pub = self
            .tags(
                FLUTTER_MODULE,
                "flutter/pub:extensions.bzl",
                "pub",
                "from_lock",
            )
            .map(|call| ("pub.from_lock", call));
        let own = self
            .dx_tags("dart", "pub", "from_lock")
            .chain(self.dx_tags("flutter", "pub", "from_lock"))
            .chain(self.dx_tags(DX_PUB_TOOLS_PACKAGE, DX_PUB_TOOLS_EXTENSION, "from_lock"))
            .map(|call| ("pub.from_lock", call));
        dart.chain(flutter_pub)
            .chain(own)
            .map(|(tag, call)| {
                Ok(PubLock {
                    line: call.line,
                    lock: required(call, tag, "lock")?,
                    name: required(call, tag, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn ruby_locks(&self) -> Result<Vec<RubyLock<'_>>, ModuleError> {
        const TAG: &str = "ruby.lock";
        self.dx_tags("ruby", "ruby", "lock")
            .map(|call| {
                Ok(RubyLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn swiftpm_locks(&self) -> Result<Vec<SwiftPmLock<'_>>, ModuleError> {
        const TAG: &str = "swiftpm.lock";
        self.dx_tags("swift", "swiftpm", "lock")
            .map(|call| {
                Ok(SwiftPmLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn uv_projects(&self) -> Result<Vec<UvProject<'_>>, ModuleError> {
        const TAG: &str = "uv.project";
        self.tags(PY_MODULE, "uv:extensions.bzl", "uv", "project")
            .chain(
                DX_UV_EXTENSIONS
                    .into_iter()
                    .flat_map(|(package, name)| self.dx_tags(package, name, "project")),
            )
            .map(|call| {
                Ok(UvProject {
                    hub_name: required(call, TAG, "hub_name")?,
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    pyproject: required(call, TAG, "pyproject")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn zig_locks(&self) -> Result<Vec<ZigLock<'_>>, ModuleError> {
        const TAG: &str = "zig.lock";
        let own = self.tags_of("//zig:extensions.bzl", "zig", "lock");
        self.tags(RUBY_MODULE, "zig:extensions.bzl", "zig", "lock")
            .chain(own)
            .map(|call| {
                Ok(ZigLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    #[inline]
    pub fn cargo_hubs(&self) -> Result<Vec<CargoHub<'_>>, ModuleError> {
        let proxies = self.crate_proxies();
        let mut hubs = Vec::new();
        for call in &self.calls {
            let Some((proxy, "from_cargo")) = call.name.rsplit_once('.') else {
                continue;
            };
            if !proxies.contains(&proxy) {
                continue;
            }
            let computed = ModuleError::ComputedCargoHub { line: call.line };
            if call.unpacked {
                return Err(computed);
            }
            let Some(name) = call.arg("name").and_then(Value::as_str_literal) else {
                return Err(computed);
            };
            let label = |arg: &str| match call.arg(arg).map(Value::as_str_literal) {
                None => Ok(None),
                Some(Some(literal)) => Ok(Some(literal.value.as_str())),
                Some(None) => Err(computed.clone()),
            };
            hubs.push(CargoHub {
                cargo_lock: label("cargo_lock")?,
                cargo_toml: label("cargo_toml")?,
                line: call.line,
                name: &name.value,
            });
        }
        Ok(hubs)
    }

    #[must_use]
    #[inline]
    pub fn cargo_apparent(&self, hub: &CargoHub<'_>) -> Option<&str> {
        let proxies = self.crate_proxies();
        for call in self.calls_named("use_repo") {
            if !call
                .positional
                .first()
                .and_then(Value::as_ident)
                .is_some_and(|word| proxies.contains(&word))
            {
                continue;
            }
            if let Some((alias, _)) = call.repo_imports().find(|import| import.1 == hub.name) {
                return Some(alias);
            }
        }
        None
    }

    fn crate_proxies(&self) -> Vec<&str> {
        let dx = self.repo_name(RUBY_MODULE).unwrap_or(RUBY_MODULE);
        let rs = self.repo_name(RS_MODULE).unwrap_or(RS_MODULE);
        let known = [
            (format!("@{rs}//rs:extensions.bzl"), "crate"),
            (format!("@{dx}//rust:extensions.bzl"), "cargo"),
            ("//rust:extensions.bzl".to_owned(), "cargo"),
        ];
        self.calls_named("use_extension")
            .filter(|call| {
                let file = extension_arg(call, 0, "extension_bzl_file");
                let extension = extension_arg(call, 1, "extension_name");
                known
                    .iter()
                    .any(|entry| file == Some(entry.0.as_str()) && extension == Some(entry.1))
            })
            .filter_map(|call| call.binding.as_deref())
            .collect()
    }
}
