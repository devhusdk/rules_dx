Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$letter = 'V'
$maximum = [math]::Floor((Get-Volume -DriveLetter D).SizeRemaining * 0.8 / 1MB)
@(
    "create vdisk file=D:\dx-copies.vhdx maximum=$maximum type=expandable"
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
