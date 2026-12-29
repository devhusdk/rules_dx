package common

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestMayBeOutput(t *testing.T) {
	root := t.TempDir()
	for name, content := range map[string]string{
		"file.txt": "",
		"rules.bzl": `def _impl(ctx):
    pass

quiet = rule(implementation = _impl, attrs = {"deps": attr.label_list()})
writes = rule(implementation = _impl, attrs = {"made": attr.output()})
boxed = macro(implementation = _impl)
copied = rule(implementation = _impl, attrs = {"out": attr.output()})
`,
		"defs.bzl": `load("@ext//:defs.bzl", "unseen", "unseen_test")
load(":rules.bzl", "boxed", "quiet", "writes")

def named(name, suffix = ".txt", **kwargs):
    out = "%s_made" % name + suffix
    native.genrule(name = name + "_gen", outs = [out], cmd = "", **kwargs)

def outer(name):
    named(name = name + "_in", suffix = ".md")

def loops(name, langs):
    for lang in langs:
        native.genrule(name = name + lang, outs = ["{}.{}".format(name, lang)], cmd = "")

def rebound(name):
    out = name
    out = out + ".txt"
    native.genrule(name = name, outs = [out], cmd = "")

def passed(name, make):
    make(name = name)

def external(name):
    unseen(name = name)

def external_test(name):
    unseen_test(name = name)

def external_out(name):
    unseen(name = name, out = name + ".js")

def emit(name, out):
    native.genrule(name = name, outs = [out, name + ".map.js"], cmd = "")

def bundle(name):
    emit(name = name, out = name + ".js")

def mapped_binary(name):
    native.genrule(name = name + "_map", outs = [name + ".map.js"], cmd = "")

def mapped_test(name):
    mapped_binary(name = name)

def wrapped(name):
    mapped_test(name = name)
`,
	} {
		if err := os.WriteFile(filepath.Join(root, name), []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	const defs = "load(\":defs.bzl\", \"bundle\", \"emit\", \"external\", \"external_out\", \"external_test\", \"mapped_binary\", \"mapped_test\", \"wrapped\", \"loops\", \"named\", \"outer\", \"passed\", \"rebound\")\nload(\"//:rules.bzl\", \"boxed\", \"copied\", \"quiet\", \"writes\")\nload(\"//:gone.bzl\", \"lost\", \"lost_test\")\n"
	const declared = "genrule(\n    name = \"texts\",\n    outs = [\"a.txt\"],\n)\n\nwrite_file(\n    name = \"b\",\n    out = \"b.txt\",\n)\n"
	cases := []struct {
		name, build, entry string
		want               bool
	}{
		{name: "no build file content", entry: "gone.txt"},
		{name: "listed in outs", build: declared, entry: "a.txt", want: true},
		{name: "named by out", build: declared, entry: "b.txt", want: true},
		{name: "rule name", build: declared, entry: "texts", want: true},
		{name: "every output is declared", build: declared, entry: "gone.txt"},
		{name: "rules without outputs", build: "package(default_visibility = [])\n\nexports_files([\"x\"])\n\nfilegroup(name = \"f\")\n\nown_library(name = \"o\")\n", entry: "gone.txt"},
		{name: "tests and programs", build: "sh_test(name = \"t\")\n\nsh_binary(name = \"b\")\n\nsh_library(name = \"l\")\n", entry: "gone.txt"},
		{name: "the program itself", build: "sh_binary(name = \"b\")\n", entry: "b", want: true},
		{name: "macro that declares no output", build: "stamp(name = \"s\")\n", entry: "s.txt", want: true},
		{name: "macro without a name", build: "stamps()\n", entry: "s.txt", want: true},
		{name: "rules made in a comprehension", build: "[genrule(name = n, outs = [n + \".txt\"]) for n in [\"s\"]]\n", entry: "s.txt", want: true},
		{name: "comprehension that writes other files", build: "[genrule(name = n + \"_gen\", outs = [n + \".txt\"]) for n in [\"s\"]]\n", entry: "s.md"},
		{name: "macro that writes the file", build: defs + "named(name = \"s\")\n", entry: "s_made.txt", want: true},
		{name: "macro that writes another file", build: defs + "named(name = \"s\")\n", entry: "s.txt"},
		{name: "macro with another argument", build: defs + "named(name = \"s\", suffix = \".md\")\n", entry: "s_made.txt"},
		{name: "macro of a macro", build: defs + "outer(name = \"s\")\n", entry: "s_in_made.md", want: true},
		{name: "macro of a macro with another file", build: defs + "outer(name = \"s\")\n", entry: "s_made.txt"},
		{name: "outputs of a loop", build: defs + "loops(name = \"s\", langs = [\"go\"])\n", entry: "s.go", want: true},
		{name: "outputs of a loop with another name", build: defs + "loops(name = \"s\", langs = [\"go\"])\n", entry: "t_go"},
		{name: "variable assigned twice", build: defs + "rebound(name = \"s\")\n", entry: "s.txt", want: true},
		{name: "function passed to a macro", build: defs + "passed(name = \"s\", make = lost)\n", entry: "s.txt", want: true},
		{name: "macro that calls another repository", build: defs + "external(name = \"s\")\n", entry: "s.txt", want: true},
		{name: "macro that writes more than its out", build: defs + "emit(name = \"s\", out = \"s.js\")\n", entry: "s.map.js", want: true},
		{name: "macro with an out, another file", build: defs + "emit(name = \"s\", out = \"s.js\")\n", entry: "t.js"},
		{name: "macro of a macro with an out", build: defs + "bundle(name = \"s\")\n", entry: "s.map.js", want: true},
		{name: "macro of a macro with an out, another file", build: defs + "bundle(name = \"s\")\n", entry: "t.js"},
		{name: "macro named like a program", build: defs + "mapped_binary(name = \"s\")\n", entry: "s.map.js", want: true},
		{name: "macro named like a test", build: defs + "mapped_test(name = \"s\")\n", entry: "s.map.js", want: true},
		{name: "macro of a macro named like a test", build: defs + "wrapped(name = \"s\")\n", entry: "s.map.js", want: true},
		{name: "macro named like a test, another file", build: defs + "mapped_test(name = \"s\")\n", entry: "t.js"},
		{name: "macro that calls a test of another repository", build: defs + "external_test(name = \"s\")\n", entry: "s.txt", want: true},
		{name: "macro that calls another repository with an out", build: defs + "external_out(name = \"s\")\n", entry: "s.txt", want: true},
		{name: "rule with an out", build: defs + "copied(name = \"s\", out = \"s.txt\")\n", entry: "s.txt", want: true},
		{name: "rule with another out", build: defs + "copied(name = \"s\", out = \"s.txt\")\n", entry: "t.txt"},
		{name: "test in a missing file", build: defs + "lost_test(name = \"s\")\n", entry: "s.txt", want: true},
		{name: "macro in a missing file", build: defs + "lost(name = \"s\")\n", entry: "s.txt", want: true},
		{name: "rule without output attributes", build: defs + "quiet(name = \"s\")\n", entry: "s.txt"},
		{name: "rule with an output attribute", build: defs + "writes(name = \"s\", made = \"s.txt\")\n", entry: "s.txt", want: true},
		{name: "symbolic macro", build: defs + "boxed(name = \"s\")\n", entry: "s.txt", want: true},
		{name: "symbolic macro with another name", build: defs + "boxed(name = \"s\")\n", entry: "t.txt"},
		{name: "two macros, one unknown", build: defs + "quiet(name = \"q\")\n\nlost(name = \"s\")\n", entry: "t.txt", want: true},
		{name: "file on disk", build: "stamp(name = \"s\")\n", entry: "file.txt"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			file, err := rule.LoadData("BUILD.bazel", "", []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args := language.GenerateArgs{Config: &config.Config{RepoRoot: root}, File: file}
			if got := MayBeOutput(args, map[string]rule.KindInfo{"own_library": {}})(tc.entry); got != tc.want {
				t.Errorf("MayBeOutput(%q) = %v, want %v", tc.entry, got, tc.want)
			}
		})
	}
}

func TestUnreadableMacroFileIsAnError(t *testing.T) {
	for _, tc := range []struct {
		name, directory string
		want            []string
	}{
		{name: "missing"},
		{name: "unreadable", directory: "defs.bzl", want: []string{"starlark: : read defs.bzl: "}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			if err := os.MkdirAll(filepath.Join(root, tc.directory), 0o755); err != nil {
				t.Fatal(err)
			}
			file, err := rule.LoadData(filepath.Join(root, "BUILD.bazel"), "", []byte("load(\":defs.bzl\", \"made\")\n\nmade(name = \"s\")\n"))
			if err != nil {
				t.Fatal(err)
			}
			Errors.Reset()
			MayBeOutput(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, File: file}, nil)("s.txt")
			got := Messages(Errors.Take())
			if len(got) != len(tc.want) || len(got) > 0 && !strings.HasPrefix(got[0], tc.want[0]) {
				t.Errorf("errors = %q, want %q", got, tc.want)
			}
		})
	}
}
