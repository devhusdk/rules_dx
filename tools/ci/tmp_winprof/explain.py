import collections, os, re, subprocess, time
from pathlib import Path

temp = Path(os.environ["RUNNER_TEMP"])
target = "//javascript/private/quality:all"


def bazel(*args):
    return subprocess.run(["bazel", *args], stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace")


output_base = Path(bazel("info", "output_base").stdout.strip())


def java_lines():
    log = output_base / "java.log"
    return log.read_text(errors="replace").splitlines() if log.exists() else []


def step(label, *extra):
    explain = temp / ("explain-%s.log" % label.replace(" ", "-"))
    seen = len(java_lines())
    start = time.monotonic()
    done = bazel("build", target, "--explain=%s" % explain.as_posix(), "--verbose_explanations", *extra)
    print("== %s: exit %d, %.1fs" % (label, done.returncode, time.monotonic() - start))
    for line in done.stderr.splitlines():
        if re.search(r"INFO: .*(process|Analyzed|discard)|^ERROR", line):
            print("   " + line[:200])
    lines = explain.read_text(errors="replace").splitlines() if explain.exists() else []
    reasons = collections.Counter()
    samples = {}
    for line in lines:
        found = re.match(r"Executing action '(\S+ \S+).*?': (.*)$", line)
        if found:
            key = (found[1].split()[0], re.sub(r"'[^']*'|\S*[/\\]\S*", "X", found[2])[:120])
            reasons[key] += 1
            samples.setdefault(key, line)
    for key, count in reasons.most_common(12):
        print("   %4d %s: %s" % (count, *key))
        print("        " + samples[key][:400])
    for line in java_lines()[seen:]:
        if re.search(r"modified (source|output) files|Found \d+ modified|milliseconds doing invalidation of", line) and "--" not in line:
            print("   java " + line.split("] ", 1)[-1][:200])
    print(flush=True)


step("prime")
step("noop")
step("other starlark flag", "--@rules_dx//config:clippy_output_diagnostics=true")
step("back")
step("dx build dev", "--config=dx_build_dev")
step("back again")
bazel("shutdown")
step("new server")
bin_dir = Path(bazel("info", "bazel-bin").stdout.strip())
links = sorted((bin_dir / "javascript/private/quality/node_modules").iterdir())[:8]
for link in links:
    if link.is_symlink():
        print("link", link.name, "->", os.readlink(link), link.lstat().st_mtime_ns)
    else:
        print("not a link", link.name, link.is_dir())
