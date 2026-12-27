using System;
using System.Collections.Generic;
using System.IO;

namespace Dx.Docs.DotnetSdk;

public static class ReferenceSdk
{
    public static string Create(string root, IReadOnlyCollection<string> frameworkRefs)
    {
        if (frameworkRefs.Count == 0)
        {
            throw new ArgumentException(
                "the library has no framework reference assemblies",
                nameof(frameworkRefs)
            );
        }
        Directory.CreateDirectory(root);
        string host = Path.Combine(root, OperatingSystem.IsWindows() ? "dotnet.exe" : "dotnet");
        File.WriteAllBytes(host, Array.Empty<byte>());
        if (!OperatingSystem.IsWindows())
        {
            File.SetUnixFileMode(
                host,
                UnixFileMode.UserRead
                    | UnixFileMode.UserWrite
                    | UnixFileMode.UserExecute
                    | UnixFileMode.GroupRead
                    | UnixFileMode.GroupExecute
                    | UnixFileMode.OtherRead
                    | UnixFileMode.OtherExecute
            );
        }
        string runtime = Environment.Version.ToString(2);
        string refDirectory = Path.Combine(
            root,
            "packs",
            "Microsoft.NETCore.App.Ref",
            runtime + ".0",
            "ref",
            "net" + runtime
        );
        Directory.CreateDirectory(refDirectory);
        foreach (string reference in frameworkRefs)
        {
            string target = Path.Combine(refDirectory, Path.GetFileName(reference));
            if (File.Exists(target))
            {
                continue;
            }
            // Why: File.Copy keeps the read-only attribute of the input, and Windows refuses to delete a read-only file.
            File.WriteAllBytes(target, File.ReadAllBytes(Path.GetFullPath(reference)));
        }
        return host;
    }
}
