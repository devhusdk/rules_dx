import collections, os, re, shutil, sys

root = "\\\\?\\" + sys.argv[1].replace("/", "\\")
logical = collections.Counter()
files = collections.Counter()
rounded = collections.Counter()
small = collections.Counter()
seen = {}
copies = collections.Counter()
tree_size = collections.Counter()
origin = collections.Counter()
top = collections.Counter()
testlogs = set()
dup = collections.Counter()
denied = 0
external = collections.Counter()


def category(rel):
    p = rel.split("\\")
    if p[0] == "dx-nested":
        return "dx-nested", None, None
    if "bazel-out" in p:
        i = p.index("bazel-out")
        q = p[i + 1 :]
        for k, part in enumerate(q):
            if part.endswith(".runfiles"):
                return "runfiles trees", "\\".join(q[: k + 1]), "\\".join(q[k + 1 : k + 2])
        if q and q[0].startswith("_"):
            return "bazel-out\\" + q[0], None, None
        if len(q) > 1 and q[1] == "testlogs":
            return "testlogs", None, None
        return "other bazel-out", None, None
    if len(p) > 2 and p[0] == "bz":
        return "bz\\<base>\\" + p[2] if len(p) > 3 else "bz\\<base> files", None, None
    return p[0], None, None


stack = [root]
while stack:
    d = stack.pop()
    try:
        entries = list(os.scandir(d))
    except OSError:
        denied += 1
        continue
    for e in entries:
        try:
            st = e.stat(follow_symlinks=False)
        except OSError:
            denied += 1
            continue
        if st.st_file_attributes & 0x400:
            continue
        rel = e.path[len(root) :].lstrip("\\")
        if st.st_file_attributes & 0x10:
            stack.append(e.path)
            if "\\testlogs\\" in rel:
                testlogs.add(rel.split("\\testlogs\\", 1)[1])
            continue
        cat, tree, repo = category(rel)
        size = st.st_size
        logical[cat] += size
        if "\\external\\" in rel and cat.endswith("external"):
            external[rel.split("\\")[3]] += size
        files[cat] += 1
        rounded[cat] += (size + 4095) // 4096 * 4096
        key = (e.name.lower(), size, st.st_mtime_ns)
        if size:
            copies[key] += 1
            if key in seen:
                dup[cat] += size
            seen[key] = size
        if tree:
            tree_size[tree] += size
            origin[repo] += size
            top[key[:2]] += size
g = 1e9
print("category | GB | GB in 4K clusters | files | GB with an identical name, size and mtime seen earlier")
for c, n in logical.most_common():
    print(f"{c} | {n/g:.2f} | {rounded[c]/g:.2f} | {files[c]} | {dup[c]/g:.2f}")
total = sum(logical.values())
print(f"total {total/g:.2f} GB, distinct {sum(seen.values())/g:.2f} GB, unreadable {denied}")
ran = never = 0
nr = nn = 0
for t, n in tree_size.items():
    m = re.sub(r"^[^\\]+\\bin\\", "", t)[: -len(".runfiles")]
    m = re.sub(r"\.(exe|bat|cmd|sh)$", "", m)
    if m in testlogs:
        ran += n
        nr += 1
    else:
        never += n
        nn += 1
print(f"runfiles trees with test logs {nr}: {ran/g:.2f} GB; without {nn}: {never/g:.2f} GB")
print("external by repo:", [(k, round(v / g, 2)) for k, v in external.most_common(25)])
print("runfiles by repo:", [(k, round(v / g, 2)) for k, v in origin.most_common(15)])
print("runfiles by file:", [(k[0], round(v / g, 2)) for k, v in top.most_common(15)])
print("largest trees:", [(k[-80:], round(v / g, 2)) for k, v in tree_size.most_common(8)])
over = [k for k, v in copies.items() if v > 1023]
print(f"files with more than 1023 copies: {len(over)}, highest {copies.most_common(1)[0][1]}")
u = shutil.disk_usage(sys.argv[1])
print(f"volume {sys.argv[1]} used {u.used/g:.2f} GB")
v = "D:\\dx-copies.vhdx"
if os.path.exists(v):
    print(f"vhdx {os.path.getsize(v)/g:.2f} GB")
u = shutil.disk_usage("D:\\")
print(f"D: size {u.total/g:.2f} used {u.used/g:.2f} free {u.free/g:.2f} GB")
