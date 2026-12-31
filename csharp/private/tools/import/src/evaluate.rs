use alloc::collections::BTreeMap;
use core::iter::repeat_n;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::path::Path;
use std::thread;

use dx_lock::{Error, Scratch};
use serde::Deserialize;

const ITEMS: &str = "-getItem:Compile,PackageReference,PackageVersion,PackageDownload,GlobalPackageReference,Reference,DotNetCliToolReference,Using,EmbeddedResource,None,Content,InternalsVisibleTo,AssemblyAttribute";
const PROPERTIES: &str = "-getProperty:TargetFramework,TargetFrameworks,TargetFrameworkVersion,FSCorePackageVersion,AllowUnsafeBlocks,AssemblyName,DefineConstants,DocumentationFile,LangVersion,MaxSupportedLangVersion,Nullable,RestoreProjectStyle,RootNamespace,TreatWarningsAsErrors,NoWarn,WarningsNotAsErrors,SignAssembly,AssemblyOriginatorKeyFile,PublicSign,DelaySign";
const JOBS: usize = 8;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Evaluation {
    pub(crate) items: Items,
    pub(crate) properties: Properties,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Items {
    #[serde(rename = "AssemblyAttribute")]
    pub(crate) attributes: Vec<Item>,
    #[serde(rename = "DotNetCliToolReference")]
    pub(crate) cli_tools: Vec<Item>,
    pub(crate) compile: Vec<Item>,
    pub(crate) content: Vec<Item>,
    #[serde(rename = "PackageDownload")]
    pub(crate) downloads: Vec<Item>,
    #[serde(rename = "EmbeddedResource")]
    pub(crate) embedded: Vec<Item>,
    #[serde(rename = "InternalsVisibleTo")]
    pub(crate) friends: Vec<Item>,
    #[serde(rename = "GlobalPackageReference")]
    pub(crate) global: Vec<Item>,
    #[serde(rename = "Reference")]
    pub(crate) libraries: Vec<Item>,
    pub(crate) none: Vec<Item>,
    #[serde(rename = "PackageReference")]
    pub(crate) packages: Vec<Item>,
    #[serde(rename = "Using")]
    pub(crate) usings: Vec<Item>,
    #[serde(rename = "PackageVersion")]
    pub(crate) versions: Vec<Item>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub(crate) struct Item {
    pub(crate) alias: String,
    pub(crate) copy_to_output_directory: String,
    #[serde(rename = "DefiningProjectFullPath")]
    pub(crate) defined_in: String,
    pub(crate) hint_path: String,
    pub(crate) identity: String,
    pub(crate) is_implicitly_defined: String,
    #[serde(rename = "Static")]
    pub(crate) is_static: String,
    pub(crate) link: String,
    pub(crate) logical_name: String,
    #[serde(rename = "_Parameter1")]
    pub(crate) parameter: String,
    pub(crate) version: String,
    pub(crate) version_override: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Properties {
    pub(crate) allow_unsafe_blocks: String,
    pub(crate) assembly_name: String,
    pub(crate) define_constants: String,
    pub(crate) delay_sign: String,
    pub(crate) documentation_file: String,
    #[serde(rename = "AssemblyOriginatorKeyFile")]
    pub(crate) key_file: String,
    #[serde(rename = "FSCorePackageVersion")]
    pub(crate) fsharp_core: String,
    pub(crate) lang_version: String,
    pub(crate) max_supported_lang_version: String,
    pub(crate) no_warn: String,
    pub(crate) nullable: String,
    pub(crate) public_sign: String,
    pub(crate) restore_project_style: String,
    pub(crate) root_namespace: String,
    pub(crate) sign_assembly: String,
    pub(crate) target_framework: String,
    pub(crate) target_framework_version: String,
    pub(crate) target_frameworks: String,
    pub(crate) treat_warnings_as_errors: String,
    pub(crate) warnings_not_as_errors: String,
}

impl Properties {
    pub(crate) fn uses_package_references(&self) -> bool {
        self.restore_project_style == "PackageReference"
    }

    pub(crate) fn framework(&self) -> String {
        let old = self
            .target_framework_version
            .trim_start_matches('v')
            .replace('.', "");
        if self.target_framework.is_empty() && !old.is_empty() {
            format!("net{old}")
        } else {
            self.target_framework.clone()
        }
    }
}

pub(crate) struct Evaluator<'run> {
    pub(crate) dotnet: &'run Path,
    pub(crate) root: &'run Path,
    pub(crate) scratch: &'run Scratch,
}

pub(crate) type Evaluated = BTreeMap<String, Result<Vec<Evaluation>, Error>>;

impl Evaluator<'_> {
    pub(crate) fn all(&self, files: &[String]) -> Result<Evaluated, Error> {
        dx_atomic_fs::write_scratch(&self.scratch.tmp().join("global.json"), b"{}\n")
            .map_err(|error| Error::new(format!("global.json: {error}")))?;
        let next = AtomicUsize::new(0);
        let worker = || {
            let mut found = Vec::new();
            while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                found.push((file.clone(), self.frameworks(file)));
            }
            found
        };
        thread::scope(|scope| {
            let workers: Vec<_> = repeat_n(worker, files.len().min(JOBS))
                .map(|work| scope.spawn(work))
                .collect();
            let mut all = Evaluated::new();
            for handle in workers {
                all.extend(
                    handle
                        .join()
                        .ok()
                        .ok_or_else(|| Error::new("a thread that reads projects panicked"))?,
                );
            }
            Ok(all)
        })
    }

    fn evaluate(&self, file: &str, framework: Option<&str>) -> Result<Evaluation, Error> {
        let mut command = csharp_lock::dotnet(self.scratch, self.dotnet);
        let _args = command
            .current_dir(self.scratch.tmp())
            .arg("msbuild")
            .arg(self.root.join(file))
            .args([ITEMS, PROPERTIES])
            .args(framework.map(|name| format!("-property:TargetFramework={name}")));
        let written = csharp_lock::run_dotnet(&mut command)?;
        serde_json::from_slice(&written)
            .map_err(|error| Error::new(format!(".NET gave no package list: {error}")))
    }

    fn frameworks(&self, file: &str) -> Result<Vec<Evaluation>, Error> {
        let first = self.evaluate(file, None)?;
        let all = &first.properties.target_frameworks;
        if all.is_empty() || !first.properties.target_framework.is_empty() {
            return Ok(vec![first]);
        }
        all.split(';')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| self.evaluate(file, Some(name)))
            .collect()
    }
}
