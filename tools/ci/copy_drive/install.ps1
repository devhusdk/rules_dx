Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$disk = 'D:\dx-copies.vhdx'
$letter = 'V'
Get-Volume | Out-String | Write-Host
@(
    "create vdisk file=$disk maximum=1048576 type=expandable"
    'attach vdisk'
    'convert gpt'
    'create partition primary'
    "assign letter=$letter"
) | diskpart
if ($LASTEXITCODE -ne 0) { throw "diskpart exited $LASTEXITCODE" }
Format-Volume -DriveLetter $letter -DevDrive -Confirm:$false -Force | Out-String | Write-Host

$source = 'V:\probe\Probe.java'
$null = New-Item -ItemType Directory -Path V:\probe
$bytes = [byte[]]::new(1GB); [Random]::new(1).NextBytes($bytes)
[IO.File]::WriteAllBytes('V:\probe\data', $bytes)
Set-Content $source @'
import java.nio.file.*;
class Probe { public static void main(String[] a) throws Exception {
 for (int i = 0; i < 20; i++) Files.copy(Path.of("V:\\probe\\data"), Path.of("V:\\probe\\java" + i)); } }
'@
function Free { "$((Get-Volume -DriveLetter V).SizeRemaining) $((Get-Item $disk).Length)" }
Write-Host "before $(Free)"
Measure-Command { 1..20 | ForEach-Object { [IO.File]::Copy('V:\probe\data', "V:\probe\net$_") } } | ForEach-Object TotalSeconds | Write-Host
Write-Host "after net $(Free)"
Measure-Command { java $source } | ForEach-Object TotalSeconds | Write-Host
Write-Host "after java $(Free)"
java -version
Remove-Item -Recurse V:\probe
