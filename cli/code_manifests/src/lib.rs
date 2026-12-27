mod pyproject;

use dx_cpanfile::Cpanfile;
use dx_gemfile::Gemfile;
use dx_manifest::{Format, PackagesProps};
use dx_mix_exs::MixExs;
use dx_package_swift::PackageSwift;
use dx_rockspec::Rockspec;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Content {
    Code,
    Plain,
    Settings,
}

#[must_use]
#[inline]
pub fn content(ecosystem: &str, bytes: &[u8]) -> Content {
    let Ok(text) = core::str::from_utf8(bytes) else {
        return Content::Code;
    };
    if ecosystem == "uv" {
        return pyproject::content(text);
    }
    match format_of(ecosystem).map(|format| format.read(text)) {
        Some(Err(_)) => Content::Code,
        None | Some(Ok(_)) => Content::Plain,
    }
}

#[must_use]
#[inline]
pub fn format_of(ecosystem: &str) -> Option<&'static dyn Format> {
    Some(match ecosystem {
        "cpan" => &Cpanfile,
        "hex" => &MixExs,
        "luarocks" => &Rockspec,
        "nuget" => &PackagesProps,
        "ruby" => &Gemfile,
        "swiftpm" => &PackageSwift,
        _ => return None,
    })
}
