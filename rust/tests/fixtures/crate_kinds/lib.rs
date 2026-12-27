use const_format::formatcp;
use hello as _;
use proc_macro2::{Ident, Span};
use quote::quote;

pub const TITLE: &str = formatcp!("{} {}", "crate", "kinds");

#[must_use]
#[inline]
pub fn declare(name: &str) -> String {
    let ident = Ident::new(name, Span::call_site());
    quote!(struct #ident;).to_string()
}
