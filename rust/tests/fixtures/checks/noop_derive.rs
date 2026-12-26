//! Identity proc macro of the conformance fixture.

use proc_macro::TokenStream;

/// Returns its input unchanged.
#[proc_macro]
pub const fn noop(input: TokenStream) -> TokenStream {
    input
}
