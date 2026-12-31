$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Paging {
  [StructLayout(LayoutKind.Sequential)] struct US { public ushort Length, Max; public IntPtr Buffer; }
  [StructLayout(LayoutKind.Sequential, Pack=1)] struct TP { public int Count; public long Luid; public int Attr; }
  [DllImport("ntdll.dll")] static extern int NtCreatePagingFile(ref US name, ref long min, ref long max, uint flags);
  [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool OpenProcessToken(IntPtr p, int a, out IntPtr t);
  [DllImport("advapi32.dll", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool LookupPrivilegeValue(string s, string n, out long l);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool AdjustTokenPrivileges(IntPtr t, bool d, ref TP n, int l, IntPtr p, IntPtr r);
  public static string Create(string path, long bytes) {
    IntPtr t; OpenProcessToken(GetCurrentProcess(), 0x28, out t);
    TP tp = new TP(); tp.Count = 1; tp.Attr = 2; LookupPrivilegeValue(null, "SeCreatePagefilePrivilege", out tp.Luid);
    AdjustTokenPrivileges(t, false, ref tp, 0, IntPtr.Zero, IntPtr.Zero);
    int e = Marshal.GetLastWin32Error();
    US u = new US(); u.Buffer = Marshal.StringToHGlobalUni(path); u.Length = (ushort)(path.Length*2); u.Max = (ushort)(path.Length*2+2);
    int s = NtCreatePagingFile(ref u, ref bytes, ref bytes, 0);
    return "privilege " + e + " status 0x" + s.ToString("x8");
  }
}
'@
[Paging]::Create('\??\D:\dxpage.sys', 16GB)
Get-CimInstance Win32_PageFileUsage | Format-Table Name, AllocatedBaseSize
