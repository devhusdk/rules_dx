//! Identity proc macro of the hello fixture.

use proc_macro::TokenStream;

/// Returns its input unchanged.
#[proc_macro]
pub const fn hello_identity(input: TokenStream) -> TokenStream {
    input
}
