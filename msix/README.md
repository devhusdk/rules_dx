# MSIX

Package a Windows binary as an MSIX. The
[MSIX page](https://devhusdk.github.io/rules_dx/docs/languages/msix.html) lists
setup, every rule and the tools dx runs.

## Packaging

### Use

First [accept the Build Tools license](#license). You need no Windows SDK or
Visual Studio install.

```python
load("@rules_dx//msix:defs.bzl", "msix_package", "msix_sign")

msix_package(
    name = "app",
    alias = "app.exe",
    binary = ":app_bin",
    data = ["greeting.txt"],
    display_name = "My app",
    identity_name = "Example.App",
    logo = "logo.png",
    notice = ["NOTICE.txt"],
    platforms = ["windows_arm64"],
    publisher = "CN=Example",
    version = "1.2.3.0",
)

msix_sign(
    name = "app_sign",
    package = ":app",
)
```

`dx generate` writes a `<binary>_msix` target when a directory has a
`Package.appxmanifest` with a PNG `Logo` beside it, a `NOTICE`, `LICENSE` or
`COPYING` file, and exactly one `*_binary`. It reads the name, publisher, version
and display name from the manifest.

Required attributes:

- `binary`: the `.exe`. DLLs in its runfiles, such as `dynamic_deps`, are
  packaged next to it.
- `identity_name`: 3 to 50 letters, digits, dots or dashes.
- `publisher`: starts with `CN=` and matches your signing certificate's subject.
- `version`: four parts, each 0 to 65535.
- `logo`: a PNG.
- `notice`: license and NOTICE files.

Optional:

- `platforms`: `windows_arm64` or `windows_x86_64`. Defaults to the current one.
- `libs`: extra DLLs, such as plugins.
- `data`: files placed under `share/`, keeping their path relative to their package.
- `alias`: a command-line name such as `app.exe`; makes it a console app.
- `application_id`: defaults to `App`.
- `display_name`, `description`, `publisher_display_name`: default to values
  derived from the identity name and publisher.
- `min_version`, `max_version_tested`: default to `10.0.17763.0` and `10.0.26100.0`.

You get an unsigned `<name>.msix` and `<name>.msix.identity.json` (identity,
family name, arch and digests). Every `.exe` and `.dll` must match the package
arch.

### Build

```sh
dx build //pkg:app
dx build --platform windows_arm64 //pkg:app
```

### Register a package

To try an unsigned package, turn on Developer Mode and run in PowerShell:

```text
mkdir $env:TEMP\app
tar -xf bazel-bin\pkg\app.msix -C $env:TEMP\app
Add-AppxPackage -Register $env:TEMP\app\AppxManifest.xml
app.exe
Get-AppxPackage -Name Example.App | Remove-AppxPackage
```

### Sign

`msix_sign` signs a copy of the package when you run it. Put a PFX password in
`DX_MSIX_PFX_PASSWORD`.

```sh
bazel run //pkg:app_sign -- -Pfx C:\certs\test.pfx -Out C:\out\app.msix
bazel run //pkg:app_sign -- -Pfx C:\certs\test.pfx -Out C:\out\app.msix -Timestamp http://timestamp.example.com
```

Flags:

- `-Pfx`: certificate with private key; its subject must equal `publisher`.
- `-Out`: where the signed copy goes. The directory must exist.
- `-Timestamp`: optional RFC 3161 server URL. Without it, nothing goes online.

It prints:

```text
signed=<path>
sha256=<digest of the signed package>
publisher=<package publisher>
signer=<certificate thumbprint>
timestamp=<server URL or none>
```

Exit codes (on failure `-Out` is not written):

- `0` signed.
- `1` `signtool` failed (for example a certificate without code signing usage),
  or the output could not be written.
- `2` missing or bad `-Pfx`, `-Out` or `-Timestamp`.
- `3` unusable certificate: wrong password, no private key, not valid now, or
  subject doesn't match the publisher.
- `4` timestamping failed.

To test, make a certificate:

```text
New-SelfSignedCertificate -Type Custom -Subject "CN=Example" -KeyUsage DigitalSignature -CertStoreLocation Cert:\CurrentUser\My -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
```

Export it with `Export-PfxCertificate`. Windows installs a signed package only
if you trust its certificate, as administrator:

```text
Import-Certificate -FilePath C:\certs\test.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople
Add-AppxPackage -Path C:\out\app.msix
```

## Toolchain

Bazel downloads `makeappx.exe` and `signtool.exe` from the
`Microsoft.Windows.SDK.BuildTools` NuGet package, under the
[Windows SDK license](https://aka.ms/WinSDKLicenseURL).

## Platforms

Builds for `windows_x86_64` and `windows_arm64`, on a Windows x64 or arm64 host.
`bazel build //...` skips these targets on Linux and macOS.

## License

Accept the license in your root `MODULE.bazel`:

```python
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["windows-sdk-buildtools"])
```

This doesn't grant you a license; you still need your own from Microsoft.
