//! Proc macro declared with the rules_rust rule, with a library dependency.

use proc_macro::TokenStream;

/// Expands to the answer of the plain crate.
#[proc_macro]
pub fn answer(_input: TokenStream) -> TokenStream {
    proc_macro_exec_plain::ANSWER
        .to_string()
        .parse()
        .unwrap_or_default()
}
