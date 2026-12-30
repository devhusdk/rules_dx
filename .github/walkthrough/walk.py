import argparse
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

STEPS = [
    ("init", ["dx", "init", "--apply", "--no-generate"]),
    ("generate", ["dx", "generate", "--apply"]),
    ("check", ["dx", "check", "//..."]),
    ("build", ["bazel", "build", "//..."]),
    ("test", ["dx", "test", "//..."]),
    ("generate-again", ["dx", "generate", "--apply"]),
    ("drift", ["git", "status", "--porcelain"]),
]


def run(argv, cwd, log):
    program = shutil.which(argv[0])
    if program is None:
        raise SystemExit(f"{argv[0]} is not on PATH")
    started = time.monotonic()
    with open(log, "wb") as out:
        code = subprocess.run([program, *argv[1:]], cwd=cwd, stdout=out, stderr=subprocess.STDOUT).returncode
    return code, time.monotonic() - started


def git(cwd, *argv):
    subprocess.run(["git", "-c", "user.name=walk", "-c", "user.email=walk@example.invalid", *argv], cwd=cwd, check=True, stdout=subprocess.DEVNULL)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--projects", required=True)
    parser.add_argument("--rules-dx", required=True)
    parser.add_argument("--work", required=True)
    parser.add_argument("--only", nargs="*")
    args = parser.parse_args()
    work = Path(args.work).resolve()
    checkout = Path(args.rules_dx).resolve().as_posix()
    names = args.only or sorted(entry.name for entry in Path(args.projects).iterdir())
    summary = []
    for name in names:
        root = work / name
        shutil.copytree(Path(args.projects) / name, root)
        logs = work / "logs" / name
        logs.mkdir(parents=True)
        git(root, "init", "--quiet")
        git(root, "add", "--all")
        git(root, "commit", "--quiet", "-m", "start")
        for step, argv in STEPS:
            if step == "init" and sys.platform == "win32":
                argv = [*argv, "--accept-license", "visual-studio-build-tools"]
            log = logs / f"{step}.log"
            code, seconds = run(argv, root, log)
            text = log.read_text(encoding="utf-8", errors="replace")
            line = f"{name} {step}: exit {code} in {seconds:.0f} s"
            if step == "drift" and text.strip():
                line += " (dirty)"
            summary.append(line)
            print(f"::group::{line}", flush=True)
            sys.stdout.buffer.write("\n".join(text.splitlines()[-150:]).encode("utf-8", errors="replace") + b"\n")
            print("::endgroup::", flush=True)
            if step == "init" and code == 0:
                with open(root / "MODULE.bazel", "a", encoding="utf-8", newline="\n") as module:
                    module.write(f'\nlocal_path_override(\n    module_name = "rules_dx",\n    path = "{checkout}",\n)\n')
            if step == "generate":
                git(root, "add", "--all")
                git(root, "commit", "--quiet", "--allow-empty", "-m", "generated")
        subprocess.run([shutil.which("bazel"), "shutdown"], cwd=root)
    print("\n".join(summary), flush=True)
    (work / "logs" / "summary.txt").write_text("\n".join(summary) + "\n", encoding="utf-8")


main()
