package python

import (
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestFoldersJoinTheirPackageInACircle(t *testing.T) {
	const top, below = "from .sub import b\n", "from .. import a\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		join  bool
	}{
		{"circle", map[string]string{"__init__.py": top, "a.py": "", "sub/__init__.py": "", "sub/b.py": below}, true},
		{"circle by full name", map[string]string{"__init__.py": top, "a.py": "", "sub/__init__.py": "", "sub/b.py": "import above.pkg.a\n"}, true},
		{"one way", map[string]string{"__init__.py": "", "a.py": "", "sub/__init__.py": "", "sub/b.py": below}, false},
		{"only a test closes it", map[string]string{"__init__.py": top, "a.py": "", "sub/__init__.py": "", "sub/b.py": "", "sub/tests/test_b.py": below}, false},
		{"conftest in a subfolder", map[string]string{"__init__.py": top, "a.py": "", "sub/__init__.py": "", "sub/b.py": below, "sub/conftest.py": ""}, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			for name, content := range tc.files {
				fixture.Write(t, root, "above/pkg/"+name, content)
			}
			c := &config.Config{RepoRoot: root, ValidBuildFileNames: []string{"BUILD.bazel"}, Exts: map[string]any{}}
			if _, owned := common.AncestorOwner(c, "above/pkg/sub"); owned != tc.join {
				t.Errorf("above/pkg/sub joins above/pkg: %v, want %v", owned, tc.join)
			}
		})
	}
}
