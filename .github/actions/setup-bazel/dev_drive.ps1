Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$letter = 'V'
$disk = if (Test-Path -Path 'D:\') { 'D' } else { 'C' }
$megabytes = [Math]::Floor([IO.DriveInfo]::new($disk).AvailableFreeSpace / 1MB)
$commands = Join-Path $env:RUNNER_TEMP 'dx-dev-drive.diskpart'
Set-Content -Path $commands -Value @(
    "create vdisk file=`"${disk}:\dx-dev-drive.vhdx`" maximum=$megabytes type=expandable"
    'attach vdisk'
    'convert gpt'
    'create partition primary'
    "assign letter=$letter"
)
diskpart /s $commands
Format-Volume -DriveLetter $letter -DevDrive -Force -Confirm:$false
fsutil devdrv query "${letter}:"
Add-Content -Path $env:GITHUB_OUTPUT -Value "root=${letter}:"
