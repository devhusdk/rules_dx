package common

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestMayBeOutput(t *testing.T) {
	root := t.TempDir()
	if err := os.WriteFile(filepath.Join(root, "file.txt"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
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
