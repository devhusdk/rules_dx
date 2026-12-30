import collections, json, os, re, shutil, subprocess, tarfile, time
from pathlib import Path

temp = Path(os.environ["RUNNER_TEMP"])
repo = Path.cwd()
work = temp / "big"
work.mkdir()
tarfile.open(repo / "tools/ci/tmp_winprof/big.tgz").extractall(work, filter="fully_trusted")
shutil.rmtree(work / ".cache", ignore_errors=True)
module = work / "MODULE.bazel"
module.write_text(module.read_text().replace('"/home/user/rules_dx"', '"%s"' % repo.as_posix()))
if os.name == "nt":
    with module.open("a") as out:
        out.write('dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")\ndx_licenses.accept(ids = ["visual-studio-build-tools"])\n')
shutil.copy(repo / ".bazelversion", work / ".bazelversion")
rc = work / "user.bazelrc"
base = "common --disk_cache=%s\n" % (temp / "dc").as_posix()
rc.write_text(base)
dx = os.environ.get("DX_UNDER_TEST") or shutil.which("dx")
bep = temp / "bep.json"
skip = re.compile(r"--(client_env|default_override|rc_source|startup_time|command_wait_time|binary_path|client_cwd|build_event_binary_file|build_event_json_file|isatty|terminal_columns)\b")


def run(*args, show=True):
    start = time.monotonic()
    done = subprocess.run(args, cwd=work, stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace")
    if show:
        print("== %s: exit %d, %.0fs" % (" ".join(map(str, args[1:]))[:60], done.returncode, time.monotonic() - start), flush=True)
        for line in done.stderr.splitlines():
            if re.search(r"INFO: .*(process|Analyzed|discard|Found .* target)|^ERROR", line):
                print("   " + line[:200])
    return done


def snapshot():
    found = {}
    out = Path(run("bazel", "info", "output_path", show=False).stdout.strip())
    for root in out.glob("*/bin/external/rules_dx+/javascript/private/quality/node_modules"):
        stack = [str(root)]
        while stack:
            for entry in os.scandir(stack.pop()):
                if entry.is_symlink() or getattr(entry, "is_junction", lambda: False)():
                    info = entry.stat(follow_symlinks=False)
                    directory = bool(getattr(info, "st_file_attributes", 0) & 16)
                    found[entry.path[len(str(out)):]] = (os.readlink(entry.path), info.st_mtime_ns, directory)
                elif entry.is_dir(follow_symlinks=False):
                    stack.append(entry.path)
    return found


last = {}


def disk(label):
    global last
    now = snapshot()
    both = now.keys() & last.keys()
    kinds = collections.Counter((path.split("\\" if os.name == "nt" else "/")[1], value[2]) for path, value in now.items())
    print("   disk after %s: %d links, %d added, %d gone, %d retargeted, %d rewritten, (config, dir link) %s" % (label, len(now), len(now.keys() - last.keys()), len(last.keys() - now.keys()), sum(now[p][0] != last[p][0] for p in both), sum(now[p][1] != last[p][1] for p in both), dict(kinds)))
    for path in [p for p in sorted(both) if now[p][0] != last[p][0] or now[p][2] != last[p][2]][:3]:
        print("      %s: %s -> %s" % (path, last[path], now[path]))
    last = now


def replay(label):
    explain = temp / "explain.log"
    explain.unlink(missing_ok=True)
    done = run("bazel", "test", *options, "--explain=%s" % explain.as_posix(), "--verbose_explanations", *patterns, show=False)
    print("   replay exit %d: %s" % (done.returncode, [l[:200] for l in done.stderr.splitlines() if re.search(r"^ERROR|processes|Executed", l)][:4]), flush=True)
    reasons = collections.Counter()
    for line in explain.read_text(errors="replace").splitlines():
        found = re.match(r"Executing action '(\S+) .*?': (.*)$", line)
        if found:
            reasons[(found[1], found[2][:60])] += 1
    print("   replay after %s: %s" % (label, dict(reasons)), flush=True)
    disk("replay")


def step(label, *args):
    run(*args)
    disk(label)
    replay(label)


run("git", "init", "-q")
run("git", "add", "-A")
run("git", "-c", "user.name=ci", "-c", "user.email=ci@example.invalid", "commit", "-qm", "base")
run(dx, "generate", "--apply")
run(dx, "check", "//ts/...")
rc.write_text(base + "test --build_event_json_file=%s\n" % bep.as_posix())
run(dx, "check", "//ts/...")
expanded = []
options = []
for line in bep.read_text(errors="replace").splitlines():
    event = json.loads(line)
    expanded += event.get("id", {}).get("pattern", {}).get("pattern", [])
    if "unstructuredCommandLine" in event:
        args = event["unstructuredCommandLine"]["args"]
        options = [a for a in args[1:] if a.startswith("--") and not skip.match(a) and not a.startswith("--target_pattern_file")]
patterns = temp / "patterns.txt"
patterns.write_text("\n".join(expanded) + "\n")
patterns = ["--target_pattern_file=%s" % patterns.as_posix()]
secret = re.compile(r"--[^=]*(remote|credential|bes|header|disk_cache|repo_contents|experimental_repository|env)")


def shown(chosen):
    return [a for a in chosen if not secret.match(a)]


print("replaying test with %d options, %d patterns" % (len(options), len(expanded)), flush=True)
print("options: %s" % shown(options), flush=True)
rc.write_text(base)


def reruns(label, chosen):
    explain = temp / "explain.log"
    for attempt in range(2):
        explain.unlink(missing_ok=True)
        done = run("bazel", "test", *chosen, "--explain=%s" % explain.as_posix(), "--verbose_explanations", *patterns, show=False)
    changed = sum("action changed since cached execution" in line for line in explain.read_text(errors="replace").splitlines())
    print("== %s: exit %d, %d options, %d changed" % (label, done.returncode, len(chosen), changed), flush=True)
    return changed > 100


if reruns("all", options):
    if reruns("none", []):
        print("== reruns without any of the options", flush=True)
    else:
        needed = list(options)
        size = len(needed) // 2
        while size:
            index = 0
            while index < len(needed):
                rest = needed[:index] + needed[index + size:]
                if reruns("without %s" % shown(needed[index:index + size]), rest):
                    needed = rest
                else:
                    index += size
            size //= 2
        print("== needed to rerun: %s" % shown(needed), flush=True)
