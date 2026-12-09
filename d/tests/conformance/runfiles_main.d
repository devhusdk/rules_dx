module runfiles_main;

import std.algorithm.iteration : filter, map;
import std.algorithm.searching : startsWith;
import std.exception : enforce;
import std.file : readText;
import std.process : environment;
import std.stdio : File, write;
import std.string : chomp;

private string fromManifest(string manifest, string rpath)
{
    auto hits = File(manifest).byLineCopy
        .map!(line => line.chomp("\r"))
        .filter!(entry => entry.startsWith(rpath ~ " "));
    enforce(!hits.empty, "runfile not in manifest: " ~ rpath);
    return hits.front[rpath.length + 1 .. $];
}

/// Resolves a runfile path through the directory or the manifest.
///
/// Params:
///     rpath = the runfile path relative to the runfiles root
///
/// Returns: the absolute path of the runfile
///
/// Throws: Exception when there is no runfiles tree or the manifest lacks the path
string resolve(string rpath)
{
    immutable dir = environment.get("RUNFILES_DIR", "");
    immutable manifest = environment.get("RUNFILES_MANIFEST_FILE", "");
    enforce(dir.length > 0 || manifest.length > 0, "no runfiles");
    return dir.length > 0 ? dir ~ "/" ~ rpath : fromManifest(manifest, rpath);
}

///
@system unittest
{
    immutable saved = environment.get("RUNFILES_DIR");
    scope (exit)
    {
        if (saved is null)
        {
            environment.remove("RUNFILES_DIR");
        }
        else
        {
            environment["RUNFILES_DIR"] = saved;
        }
    }
    environment["RUNFILES_DIR"] = "/runfiles";
    assert(resolve("repo/data.txt") == "/runfiles/repo/data.txt", "the directory prefixes the path");
}

void main(string[] args)
{
    write(readText(resolve(args[1])));
}
