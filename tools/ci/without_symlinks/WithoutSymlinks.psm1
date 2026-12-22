Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Add-Type -Namespace DxWithoutSymlinks -Name Token -MemberDefinition @'
[StructLayout(LayoutKind.Sequential, Pack = 4)]
private struct OnePrivilege
{
    public uint Count;
    public long Luid;
    public uint Attributes;
}

[DllImport("kernel32.dll")]
private static extern IntPtr GetCurrentProcess();

[DllImport("kernel32.dll")]
private static extern bool CloseHandle(IntPtr handle);

[DllImport("advapi32.dll", SetLastError = true)]
private static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);

[DllImport("advapi32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, SetLastError = true)]
private static extern bool LookupPrivilegeValueW(string system, string name, out long luid);

[DllImport("advapi32.dll", SetLastError = true)]
private static extern bool AdjustTokenPrivileges(IntPtr token, bool disableAll, ref OnePrivilege state, uint length, IntPtr previous, IntPtr needed);

public static bool Revoke(string name)
{
    const uint AdjustPrivileges = 0x20;
    const uint Removed = 4;
    const int NotAllAssigned = 1300;
    var privilege = new OnePrivilege { Count = 1, Attributes = Removed };
    if (!LookupPrivilegeValueW(null, name, out privilege.Luid))
    {
        throw new System.ComponentModel.Win32Exception();
    }
    if (!OpenProcessToken(GetCurrentProcess(), AdjustPrivileges, out IntPtr token))
    {
        throw new System.ComponentModel.Win32Exception();
    }
    try
    {
        bool adjusted = AdjustTokenPrivileges(token, false, ref privilege, 0, IntPtr.Zero, IntPtr.Zero);
        int code = Marshal.GetLastWin32Error();
        if (!adjusted)
        {
            throw new System.ComponentModel.Win32Exception(code);
        }
        return code != NotAllAssigned;
    }
    finally
    {
        CloseHandle(token);
    }
}
'@

function Revoke-TokenPrivilege {
    <#
    .SYNOPSIS
    Removes a privilege for good from this process and every process it starts later, and returns whether it was held.
    #>
    [OutputType([bool])]
    param([Parameter(Mandatory)][string]$Name)
    return [DxWithoutSymlinks.Token]::Revoke($Name)
}

function Test-SymlinkCreation {
    <#
    .SYNOPSIS
    Returns whether this process can create a file symlink.
    #>
    [OutputType([bool])]
    param()
    $privilegeNotHeld = 0x80070522
    $directory = [IO.Directory]::CreateTempSubdirectory('dx-symlink-probe-').FullName
    try {
        $target = Join-Path $directory 'target'
        [IO.File]::WriteAllText($target, '')
        $null = [IO.File]::CreateSymbolicLink((Join-Path $directory 'link'), $target)
        return $true
    }
    catch [IO.IOException] {
        if ($_.Exception.HResult -ne $privilegeNotHeld) {
            throw
        }
        return $false
    }
    finally {
        [IO.Directory]::Delete($directory, $true)
    }
}

function Disable-DeveloperMode {
    <#
    .SYNOPSIS
    Turns Developer Mode off on an ephemeral machine, and throws when it is on anywhere else.
    #>
    param(
        [Parameter(Mandatory)][string]$Key,
        [Parameter(Mandatory)][bool]$Ephemeral
    )
    $name = 'AllowDevelopmentWithoutDevLicense'
    # Why: a missing value means Developer Mode is off
    $values = Get-ItemProperty -Path $Key -Name $name -ErrorAction Ignore
    if ($null -eq $values -or $values.$name -eq 0) {
        return
    }
    if (-not $Ephemeral) {
        throw 'Developer Mode is on, and only a GitHub-hosted runner may have it turned off; turn it off in Windows Settings to run without symlinks'
    }
    Set-ItemProperty -Path $Key -Name $name -Value 0
}

function Invoke-WithoutSymlink {
    <#
    .SYNOPSIS
    Runs a command that cannot create symlinks and returns its exit code.
    #>
    [OutputType([int])]
    param(
        [Parameter(Mandatory)][string]$DeveloperModeKey,
        [Parameter(Mandatory)][bool]$Ephemeral,
        [Parameter(Mandatory)][string[]]$Command
    )
    $before = Test-SymlinkCreation
    Disable-DeveloperMode -Key $DeveloperModeKey -Ephemeral $Ephemeral
    $held = Revoke-TokenPrivilege -Name 'SeCreateSymbolicLinkPrivilege'
    if (Test-SymlinkCreation) {
        throw 'this process can still create a symlink with Developer Mode off and SeCreateSymbolicLinkPrivilege removed'
    }
    [Console]::Error.WriteLine("without_symlinks: could create symlinks before: $before, held SeCreateSymbolicLinkPrivilege: $held, can create symlinks now: False")
    $start = [Diagnostics.ProcessStartInfo]::new($Command[0])
    foreach ($argument in ($Command | Select-Object -Skip 1)) {
        $start.ArgumentList.Add($argument)
    }
    $null = $start.Environment.Remove('PSModulePath')
    $process = [Diagnostics.Process]::Start($start)
    $process.WaitForExit()
    return $process.ExitCode
}

function Install-GuardedShell {
    <#
    .SYNOPSIS
    Puts a .cmd for each shell first on the PATH of later workflow steps that starts the shell through the guard script.
    #>
    param(
        [Parameter(Mandatory)][string[]]$Shell,
        [Parameter(Mandatory)][string]$Directory,
        [Parameter(Mandatory)][string]$Guard,
        [Parameter(Mandatory)][string]$PathFile
    )
    $null = New-Item -ItemType Directory -Force -Path $Directory
    foreach ($path in $Shell) {
        $line = '@"{0}" -NoLogo -NoProfile -NonInteractive -File "{1}" "{2}" %*' -f [Environment]::ProcessPath, $Guard, $path
        $name = [IO.Path]::GetFileNameWithoutExtension($path)
        [IO.File]::WriteAllText((Join-Path $Directory "$name.cmd"), "$line`r`n")
    }
    [IO.File]::AppendAllText($PathFile, "$Directory`n")
}

Export-ModuleMember -Function Disable-DeveloperMode, Install-GuardedShell, Invoke-WithoutSymlink, Revoke-TokenPrivilege, Test-SymlinkCreation
