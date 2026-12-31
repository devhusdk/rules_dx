Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

Add-Type -Namespace DxWindowsRunner -Name PageFile -MemberDefinition @'
[DllImport("ntdll.dll")]
private static extern int RtlAdjustPrivilege(uint privilege, bool enable, bool thread, out bool previous);

[DllImport("ntdll.dll")]
private static extern int NtCreatePagingFile(ref UnicodeString name, ref long minimum, ref long maximum, uint priority);

[DllImport("ntdll.dll")]
private static extern uint RtlNtStatusToDosError(int status);

[StructLayout(LayoutKind.Sequential)]
private struct UnicodeString
{
    public ushort Length;
    public ushort MaximumLength;
    [MarshalAs(UnmanagedType.LPWStr)]
    public string Buffer;
}

public static void Create(string path, long bytes)
{
    const uint CreatePagefilePrivilege = 15;
    string native = @"\??\" + path;
    var name = new UnicodeString
    {
        Length = checked((ushort)(native.Length * 2)),
        MaximumLength = checked((ushort)(native.Length * 2 + 2)),
        Buffer = native,
    };
    bool previous;
    ThrowOnFailure(RtlAdjustPrivilege(CreatePagefilePrivilege, true, false, out previous));
    ThrowOnFailure(NtCreatePagingFile(ref name, ref bytes, ref bytes, 0));
}

private static void ThrowOnFailure(int status)
{
    if (status < 0)
    {
        throw new System.ComponentModel.Win32Exception((int)RtlNtStatusToDosError(status));
    }
}
'@

function Add-PageFile {
    <#
    .SYNOPSIS
    Adds a page file of a fixed size that Windows uses at once, without a restart.
    #>
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][long]$Bytes
    )
    [DxWindowsRunner.PageFile]::Create($Path, $Bytes)
}

function Use-TemporaryDirectory {
    <#
    .SYNOPSIS
    Creates a directory and makes it the TEMP and TMP of later workflow steps.
    #>
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$EnvironmentFile
    )
    $null = New-Item -ItemType Directory -Force -Path $Path
    [IO.File]::AppendAllText($EnvironmentFile, "TEMP=$Path`nTMP=$Path`n")
}

Export-ModuleMember -Function Add-PageFile, Use-TemporaryDirectory
