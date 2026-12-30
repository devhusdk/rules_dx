import os, re, shutil, subprocess, sys, tarfile, time
from pathlib import Path

here = Path(__file__).resolve().parent
repo = here.parents[2]
work = Path(os.environ["RUNNER_TEMP"]) / "big"
work.mkdir()
tarfile.open(here / "big.tgz").extractall(work)
shutil.rmtree(work / ".cache")
module = work / "MODULE.bazel"
module.write_text(module.read_text().replace('"/home/user/rules_dx"', '"%s"' % repo.as_posix()))
with module.open("a") as out:
    out.write('dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")\ndx_licenses.accept(ids = ["visual-studio-build-tools"])\n')
shutil.copy(repo / ".bazelversion", work / ".bazelversion")
(work / "user.bazelrc").write_text("common --disk_cache=%s\n" % (work.parent / "dc").as_posix())


def run(*args, log=True):
    start = time.monotonic()
    done = subprocess.run(args, cwd=work, stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace")
    seconds = time.monotonic() - start
    if log:
        print("%7.1fs exit=%d %s" % (seconds, done.returncode, " ".join(args[1:])), flush=True)
        for line in (done.stdout + done.stderr).splitlines():
            if re.search(r"Elapsed time|Critical Path|processes?:|^ERROR|skymeld", line, re.I):
                print("         " + line[:300], flush=True)
    broken = [line for line in (done.stdout + done.stderr).splitlines() if line.startswith("ERROR:")]
    if log and (broken or done.returncode not in (0, 1)):
        print((done.stdout + done.stderr)[-6000:])
        sys.exit("measured command did not build: %s" % " ".join(args[1:]))
    return done


dx = shutil.which("dx")
run("git", "init", "-q")
run("git", "add", "-A")
run("git", "-c", "user.name=ci", "-c", "user.email=ci@example.invalid", "commit", "-qm", "base")
run(dx, "generate", "--apply")
first = run(dx, "check", "//...")
if first.returncode:
    print((first.stdout + first.stderr)[-6000:])
run("git", "diff", "--stat")

edited = work / "go" / "big" / "p010" / "a.go"
original = edited.read_text()
counter = 1
flags = {"skymeld": "--experimental_merged_skyframe_analysis_execution", "no-skymeld": "--noexperimental_merged_skyframe_analysis_execution"}


def check(mode):
    return run(dx, "check", "//...", "--", flags[mode])


for block, mode in enumerate(["skymeld", "no-skymeld", "skymeld", "no-skymeld"]):
    print("== block %d %s" % (block, mode), flush=True)
    check(mode)
    for _ in range(3):
        print("-- no-op " + mode)
        check(mode)
    for _ in range(3):
        counter += 1
        edited.write_text(original.replace("+ 1 }", "+ %d }" % counter))
        print("-- edit " + mode)
        check(mode)
for mode in ["skymeld", "no-skymeld", "skymeld", "no-skymeld"]:
    run("bazel", "shutdown", log=False)
    print("-- fresh server " + mode, flush=True)
    check(mode)
