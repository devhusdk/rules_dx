//! Library over crates with build scripts and over a crate with a proc macro.

use const_format::formatcp;
use proc_macro2::{Ident, Span};
use quote::quote;

/// Text that a proc macro joins at compile time.
pub const TITLE: &str = formatcp!("{} {}", "crate", "kinds");

/// Returns the declaration of a unit struct.
#[must_use]
#[inline]
pub fn declare(name: &str) -> String {
    let ident = Ident::new(name, Span::call_site());
    quote!(struct #ident;).to_string()
}
