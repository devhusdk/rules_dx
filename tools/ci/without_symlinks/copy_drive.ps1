Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$letter = 'V'
@(
    'create vdisk file=D:\dx-copies.vhdx maximum=1048576 type=expandable'
    'attach vdisk'
    'convert gpt'
    'create partition primary'
    "assign letter=$letter"
) | diskpart
if ($LASTEXITCODE -ne 0) {
    throw "diskpart exited with $LASTEXITCODE"
}
Format-Volume -DriveLetter $letter -DevDrive -Force
Add-Content -Path $env:GITHUB_ENV -Value "DX_BAZEL_DRIVE=${letter}:"
