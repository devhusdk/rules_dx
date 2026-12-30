#[path = "locks_bazel.rs"]
mod locks_bazel;

#[path = "locks_cabal.rs"]
mod locks_cabal;

#[path = "locks_cargo.rs"]
mod locks_cargo;

#[path = "locks_archive_licenses.rs"]
mod locks_archive_licenses;
#[path = "locks_composer.rs"]
mod locks_composer;

#[path = "locks_cpan.rs"]
mod locks_cpan;

#[path = "locks_deno.rs"]
mod locks_deno;

#[path = "locks_dub.rs"]
mod locks_dub;

#[path = "locks_dx.rs"]
mod locks_dx;

#[path = "locks_go.rs"]
mod locks_go;

#[path = "locks_julia.rs"]
mod locks_julia;

#[path = "locks_licenses.rs"]
mod locks_licenses;

#[path = "locks_maven.rs"]
mod locks_maven;

#[path = "locks_npm_licenses.rs"]
mod locks_npm_licenses;

#[path = "locks_opam.rs"]
mod locks_opam;

#[path = "locks_pnpm.rs"]
mod locks_pnpm;

#[path = "locks_pub.rs"]
mod locks_pub;

#[path = "locks_ruby.rs"]
mod locks_ruby;

#[path = "locks_swift.rs"]
mod locks_swift;

#[cfg(test)]
#[path = "locks_tests/mod.rs"]
mod locks_tests;

#[path = "locks_uv.rs"]
mod locks_uv;

use crate::vuln::{LockedPackage, PackageSource};

pub use locks_archive_licenses::*;
pub use locks_bazel::*;
pub use locks_cabal::*;
pub use locks_cargo::*;
pub use locks_composer::*;
pub use locks_cpan::*;
pub use locks_deno::*;
pub use locks_dub::*;
pub use locks_dx::*;
pub use locks_go::*;
pub use locks_julia::*;
pub use locks_licenses::*;
pub use locks_maven::*;
pub use locks_npm_licenses::*;
pub use locks_opam::*;
pub use locks_pnpm::*;
pub use locks_pub::*;
pub use locks_ruby::*;
pub use locks_swift::*;
pub use locks_uv::*;

pub(crate) fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

#[inline]
pub fn sort_unique(out: &mut Vec<LockedPackage>) {
    type Identity<'package> = (
        &'package str,
        &'package str,
        &'package PackageSource,
        Option<&'package str>,
        Option<&'package str>,
    );
    fn identity(package: &LockedPackage) -> Identity<'_> {
        (
            &package.name,
            &package.version,
            &package.source,
            package.platform.as_deref(),
            package.revision.as_deref(),
        )
    }
    out.sort_by(|left, right| identity(left).cmp(&identity(right)));
    out.dedup_by(|later, earlier| identity(later) == identity(earlier));
}
