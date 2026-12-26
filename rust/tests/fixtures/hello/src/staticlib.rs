//! Static library of the hello fixture.

/// Exported C symbol for the native linker fixture.
#[unsafe(no_mangle)]
pub const extern "C" fn hello_staticlib() {}

#[cfg(test)]
mod tests {
    #[test]
    fn exported_symbol_is_callable() {
        super::hello_staticlib();
    }
}
