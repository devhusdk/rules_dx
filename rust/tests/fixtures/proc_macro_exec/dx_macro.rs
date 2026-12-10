//! Identity proc macro declared with the rules_dx rule.

use proc_macro::TokenStream;

/// Returns its input unchanged.
#[proc_macro]
pub const fn dx_identity(input: TokenStream) -> TokenStream {
    input
}
