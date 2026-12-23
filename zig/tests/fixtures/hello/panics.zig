noinline fn openVault() noreturn {
    @panic("the vault is locked");
}

pub fn main() void {
    openVault();
}
