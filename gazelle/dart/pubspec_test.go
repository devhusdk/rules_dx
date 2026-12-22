package dart

import (
	"maps"
	"reflect"
	"slices"
	"strings"
	"testing"
)

func keys(m map[string]bool) []string {
	return slices.Sorted(maps.Keys(m))
}

func TestParsePubspec(t *testing.T) {
	p, err := ParsePubspec([]byte(`name: demo # comment
version: 1.0.0
resolution: workspace
environment:
  sdk: ^3.5.0
dependencies:
  collection: ^1.19.0
  local:
    path: ../local
  flutter: {sdk: flutter}
dev_dependencies:
  test: ^1.25.0
workspace:
  - packages/a
  - "packages/b"
`))
	if err != nil {
		t.Fatal(err)
	}
	if p.Name != "demo" || p.Resolution != "workspace" {
		t.Errorf("got %+v", p)
	}
	if got := keys(p.Deps); !reflect.DeepEqual(got, []string{"collection", "flutter", "local"}) {
		t.Errorf("deps = %v", got)
	}
	if got := keys(p.DevDeps); !reflect.DeepEqual(got, []string{"test"}) {
		t.Errorf("dev deps = %v", got)
	}
	if !reflect.DeepEqual(p.Workspace, []string{"packages/a", "packages/b"}) {
		t.Errorf("workspace = %v", p.Workspace)
	}
}

func TestParsePubspecLists(t *testing.T) {
	for name, tc := range map[string]struct {
		src  string
		want []string
	}{
		"indented":               {"workspace:\n  - packages/a\n  - 'packages/b' # note\n", []string{"packages/a", "packages/b"}},
		"at the key's column":    {"workspace:\n- packages/a\n- packages/b\n", []string{"packages/a", "packages/b"}},
		"inline":                 {"workspace: [packages/a, 'packages/b']\n", []string{"packages/a", "packages/b"}},
		"empty inline":           {"workspace: []\n", nil},
		"under an unread key":    {"topics:\n- cli\n- build\n", nil},
		"a dash on its own line": {"screenshots:\n-\n  description: demo\n  path: a.png\n", nil},
		"under two unread keys":  {"topics:\n- cli\nplatforms:\n  linux:\nworkspace:\n- packages/a\n", []string{"packages/a"}},
	} {
		t.Run(name, func(t *testing.T) {
			p, err := ParsePubspec([]byte(tc.src + "name: demo\n"))
			if err != nil {
				t.Fatal(err)
			}
			if p.Name != "demo" || !reflect.DeepEqual(p.Workspace, tc.want) {
				t.Errorf("name = %q, workspace = %v, want demo and %v", p.Name, p.Workspace, tc.want)
			}
		})
	}
}

func TestParsePubspecRejects(t *testing.T) {
	for name, tc := range map[string]struct{ src, want string }{
		"no name":              {"version: 1.0.0\n", "has no name"},
		"bad name":             {"name: Bad-Name\n", `"Bad-Name" is not a valid pub package name`},
		"reserved":             {"name: class\n", `"class" is a Dart reserved word`},
		"leading digit":        {"name: 1abc\n", `"1abc" is not a valid pub package name`},
		"scalar deps":          {"name: a\ndependencies: foo\n", "line 2: dependencies must be a block mapping"},
		"list deps":            {"name: a\ndev_dependencies:\n- foo\n", "line 3: expected a package name in dev_dependencies"},
		"scalar workspace":     {"name: a\nworkspace: packages/a\n", "line 2: workspace must be a list"},
		"mapping workspace":    {"name: a\nworkspace:\n  a: packages/a\n", "line 3: workspace must be a list of paths"},
		"tab indentation":      {"name: a\ndependencies:\n\tfoo: any\n", "line 3: tab indentation"},
		"line without a colon": {"name: a\nversion\n", "line 2: expected a top-level key"},
	} {
		t.Run(name, func(t *testing.T) {
			_, err := ParsePubspec([]byte(tc.src))
			if err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Errorf("error = %v, want %q", err, tc.want)
			}
		})
	}
}
