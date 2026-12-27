"""The Cargo of rules_dx's own Rust toolchain extension, for the crate extension of rules_rs."""

visibility("@rules_rs//rs")

def host_cargo_label(os_name):
    """Returns the Cargo that runs on the host with this `os.name`."""
    return Label("@host_cargo//:cargo.exe" if os_name.startswith("windows") else "@host_cargo//:cargo")
