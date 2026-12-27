use dx_cpanfile::Cpanfile;
use dx_gemfile::Gemfile;
use dx_manifest::{Format, PackagesProps};
use dx_mix_exs::MixExs;
use dx_package_swift::PackageSwift;
use dx_rockspec::Rockspec;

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
