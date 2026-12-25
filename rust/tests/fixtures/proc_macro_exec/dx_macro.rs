//! Proc macro declared with the rules_dx rule, with a library dependency.

use proc_macro::TokenStream;

/// Returns its input, or the shared answer when the input is empty.
#[proc_macro]
pub fn dx_identity(input: TokenStream) -> TokenStream {
    if input.is_empty() {
        return proc_macro_exec_macro_only::ANSWER
            .to_string()
            .parse()
            .unwrap_or_default();
    }
    input
}

#[cfg(test)]
mod tests {
    #[test]
    fn links_the_library_dependency() {
        assert_eq!(proc_macro_exec_macro_only::ANSWER, 42);
    }
}
