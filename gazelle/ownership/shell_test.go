package ownership

import (
	"slices"
	"testing"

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
