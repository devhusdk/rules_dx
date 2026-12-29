package ownership

import (
	"maps"
	"slices"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestShellReferences(t *testing.T) {
	files := map[string]string{"tools/lib/x.sh": "", "tools/y.sh": "", "lib/x.sh": "", "root.sh": "", "tools/a b.sh": ""}
	config := fixture.Args(t, "", files, nil).Config
	for _, tc := range []struct {
		name, line string
		want       []string
	}{
		{"a plain path", `source lib/x.sh`, []string{"tools/lib/x.sh"}},
		{"the folder of the script", `. "$(dirname "$0")/y.sh"`, []string{"tools/y.sh"}},
		{"the folder of the sourced file", `source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/y.sh"`, []string{"tools/y.sh"}},
		{"an expansion that cuts the name", `. "${0%/*}"/y.sh`, []string{"tools/y.sh"}},
		{"backticks", ". `dirname $0`/y.sh", []string{"tools/y.sh"}},
		{"a parent folder", `. "$here/../lib/x.sh"`, []string{"lib/x.sh"}},
		{"a folder above", `. "$ROOT/root.sh"`, []string{"root.sh"}},
		{"an absolute path", `. '/lib/x.sh'`, []string{}},
		{"a space in single quotes", `. 'a b.sh'`, []string{"tools/a b.sh"}},
		{"a space", `. "$here/a b.sh"`, []string{"tools/a b.sh"}},
		{"after a test", `[ -f y.sh ] && . ./y.sh`, []string{"tools/y.sh"}},
		{"in a branch", `if true; then source y.sh; fi`, []string{"tools/y.sh"}},
		{"a directive", "# shellcheck source=lib/x.sh\n. \"$file\"", []string{"tools/lib/x.sh"}},
		{"a directive with the folder of the script", "# shellcheck disable=SC2034 source=SCRIPTDIR/y.sh\n. \"$file\"", []string{"tools/y.sh"}},
		{"a file outside the repository", `. "$here/../../y.sh"`, []string{}},
		{"a name from a variable", `. "$here/$name.sh"`, []string{}},
		{"a file that is not there", `. gone.sh`, []string{}},
		{"a comment", `# . y.sh`, []string{}},
		{"a run", `./y.sh`, []string{}},
		{"an argument", `echo source y.sh`, []string{}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := shellReferences(config, "tools/run.sh", []byte("#!/bin/sh\n"+tc.line+"\n")); !slices.Equal(got, tc.want) {
				t.Errorf("shellReferences(%q) = %q, want %q", tc.line, got, tc.want)
			}
		})
	}
}

func TestScriptFolderReferences(t *testing.T) {
	for _, tc := range []struct {
		name, script string
		want         []string
	}{
		{"dirname of zero", `"$(dirname "$0")/deploy.sh"`, []string{"deploy.sh"}},
		{"dirname of source", `cat "$(dirname "${BASH_SOURCE[0]}")/data/prod.conf"`, []string{"data/prod.conf"}},
		{"parameter expansion", `"${0%/*}/run.sh" now`, []string{"run.sh"}},
		{"quote after folder", `"$(dirname "$0")"/run.sh`, []string{"run.sh"}},
		{"variable", "dir=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\"$dir/a.sh\"; cat ${dir}/b.txt", []string{"a.sh", "b.txt"}},
		{"parent folder variable", "root=\"$(cd \"$(dirname \"$0\")/..\" && pwd)\"\n\"$root/a.sh\"", nil},
		{"other variable", `cat "$HOME/deploy.conf"`, nil},
		{"longer variable name", "dir=$(dirname \"$0\")\ncat \"$directory/a\"", nil},
		{"computed name", `cat "$(dirname "$0")/conf-$env"`, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := scriptFolderReferences([]byte(tc.script + "\n")); !slices.Equal(got, tc.want) {
				t.Errorf("scriptFolderReferences(%q) = %q, want %q", tc.script, got, tc.want)
			}
		})
	}
}

func TestProgramTargetsAreShellBinaries(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "", []byte(`
shell_binary(name = "run_bin", srcs = ["run.sh"])
shell_binary(name = "notes_bin", srcs = ["notes.txt"])
shell_test(name = "check_test", srcs = ["check_test.sh"])
`))
	if err != nil {
		t.Fatal(err)
	}
	got := programTargets(language.GenerateArgs{File: file}, kinds())
	if want := map[string]string{"run.sh": ":run_bin"}; !maps.Equal(got, want) {
		t.Errorf("programTargets = %v, want %v", got, want)
	}
}
