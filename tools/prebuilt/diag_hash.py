import hashlib, os, sys

execroot, manifest, out = sys.argv[1:]

def sha(path):
    if os.path.isdir(path):
        return "".join("\n  %s %s" % (entry, sha(os.path.join(path, entry))) for entry in sorted(os.listdir(path)))
    if not os.path.exists(path):
        return "link " + os.readlink(path) if os.path.islink(path) else "missing"
    with open(path, "rb") as handle:
        return hashlib.sha256(handle.read()).hexdigest()

with open(manifest, encoding="utf-8") as lines, open(out, "w", encoding="utf-8") as result:
    for line in lines.read().splitlines():
        if line.startswith("file "):
            result.write("%s %s\n" % (line[5:], sha(os.path.join(execroot, line[5:]))))
