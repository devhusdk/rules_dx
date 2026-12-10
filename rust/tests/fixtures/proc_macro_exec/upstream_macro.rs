//! Proc macro declared with the rules_rust rule, with a library dependency.

use proc_macro::TokenStream;

/// Expands to the answer of the crate only this macro depends on.
#[proc_macro]
pub fn answer(_input: TokenStream) -> TokenStream {
    proc_macro_exec_macro_only::ANSWER
        .to_string()
        .parse()
        .unwrap_or_default()
}
