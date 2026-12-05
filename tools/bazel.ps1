# Bazelisk runs this instead of Bazel on Windows. It runs the dx hook first, as
# tools/bazel does, unless dx itself started this Bazel.

$ErrorActionPreference = 'Stop'

# Pass the arguments on exactly as Bazelisk quoted them. Re-quoting $args in
# PowerShell 5.1 drops empty arguments and breaks ones that contain quotes.
if ([Environment]::CommandLine -notmatch '(?s) -File +("[^"]*"|\S+) ?(.*)$') {
    throw 'bazel.ps1 expects to be started by Bazelisk with -File'
}
$tail = $Matches[2]
if (-not $env:DX_BAZEL_CHILD) {
    $dx = Join-Path $PSScriptRoot 'dx.cmd'
    $code = 9009
    try {
        if ([IO.File]::Exists($dx)) {
            $hook = New-Object Diagnostics.ProcessStartInfo $dx, "worktree hook bazel -- $tail"
            $hook.UseShellExecute = $false
            $hook.RedirectStandardOutput = $true
            $hook.EnvironmentVariables['DX_BAZEL_CHILD'] = '1'
            $process = [Diagnostics.Process]::Start($hook)
            [Console]::Error.Write($process.StandardOutput.ReadToEnd())
            $process.WaitForExit()
            $code = $process.ExitCode
        }
    } catch {
        [Console]::Error.WriteLine("bazel.ps1: $_")
    }
    if ($code -in 77, 130, 143) {
        exit $code
    }
    if ($code -ne 0) {
        [Console]::Error.WriteLine("bazel.ps1: tools\dx.cmd worktree hook bazel failed (exit $code); running Bazel without it")
    }
}
$bazel = New-Object Diagnostics.ProcessStartInfo $env:BAZEL_REAL, $tail
$bazel.UseShellExecute = $false
$process = [Diagnostics.Process]::Start($bazel)
$process.WaitForExit()
exit $process.ExitCode
