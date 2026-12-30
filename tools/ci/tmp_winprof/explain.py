import collections, os, re, shutil, subprocess, tarfile, time
from pathlib import Path

temp = Path(os.environ["RUNNER_TEMP"])
workspace = Path.cwd()
repo = workspace
startup = []
target = "//javascript/private/quality:node_modules"


def bazel(*args):
    return subprocess.run(["bazel", *startup, *args], cwd=workspace, stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace")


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
    report(explain, seen)


def report(explain, seen):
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


def cycle():
    global output_base
    output_base = Path(bazel("info", "output_base").stdout.strip())
    step("prime")
    step("noop")
    step("dx build dev", "--config=dx_build_dev")
    step("back again")
    bazel("shutdown")
    step("new server")
    bazel("shutdown")
    step("third server")


cycle()

repro = temp / "repro"
repro.mkdir()
(repro / "MODULE.bazel").write_text('module(name = "repro")\n')
(repro / ".bazelversion").write_text((workspace / ".bazelversion").read_text())
(repro / "defs.bzl").write_text("""def _impl(ctx):
    tree = ctx.actions.declare_directory("store/pkg")
    ctx.actions.run_shell(outputs = [tree], command = "echo a > $1/a", arguments = [tree.path])
    outs = [tree]
    for name, target in [("to_dir", "../store/pkg"), ("to_file", "../store/pkg/a"), ("dangling", "../store/missing")]:
        link = ctx.actions.declare_symlink("links/" + name)
        ctx.actions.symlink(output = link, target_path = target)
        outs.append(link)
    return [DefaultInfo(files = depset(outs))]

links = rule(implementation = _impl)
""")
(repro / "BUILD.bazel").write_text('load(":defs.bzl", "links")\nlinks(name = "links")\n')
bazel("shutdown")
workspace, target = repro, "//:links"
for symlinks in ("on", "off"):
    print("#### repro, windows symlinks " + symlinks, flush=True)
    startup[:] = ["--%swindows_enable_symlinks" % ("" if symlinks == "on" else "no")]
    cycle()
    bazel("clean")
startup[:] = []

def big_workspace():
    global workspace, output_base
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
    explain = temp / "explain-big.log"
    base = "common --disk_cache=%s\n" % (temp / "dc").as_posix()
    rc = work / "user.bazelrc"
    rc.write_text(base)
    workspace = work
    dx = os.environ.get("DX_UNDER_TEST") or shutil.which("dx")

    def run(*args):
        start = time.monotonic()
        done = subprocess.run(args, cwd=work, stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace")
        print("== %s: exit %d, %.0fs" % (" ".join(args[1:]), done.returncode, time.monotonic() - start), flush=True)
        for line in done.stderr.splitlines():
            if re.search(r"INFO: .*(process|Analyzed|discard|Found .* target)|^ERROR", line):
                print("   " + line[:200])
        return done

    run("git", "init", "-q")
    run("git", "add", "-A")
    run("git", "-c", "user.name=ci", "-c", "user.email=ci@example.invalid", "commit", "-qm", "base")
    run(dx, "generate", "--apply")
    output_base = Path(bazel("info", "output_base").stdout.strip())
    run(dx, "check", "//...")
    run(dx, "check", "//...")
    rc.write_text(base + "test --explain=%s\ntest --verbose_explanations\n" % explain.as_posix())
    for attempt in range(2):
        seen = len(java_lines())
        run(dx, "check", "//...")
        report(explain, seen)


big_workspace()
