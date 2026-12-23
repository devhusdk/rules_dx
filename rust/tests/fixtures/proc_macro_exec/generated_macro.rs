//! Proc macro whose crate also has a generated source.

use proc_macro::TokenStream;

mod generated_answer;

/// Expands to the answer the generated source holds.
#[proc_macro]
pub fn generated_answer(_input: TokenStream) -> TokenStream {
    generated_answer::ANSWER
        .to_string()
        .parse()
        .unwrap_or_default()
}
