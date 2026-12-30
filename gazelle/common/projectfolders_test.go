package common

import (
	"slices"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestAProjectWalkHonorsExcludesThatTheWalkingPackageDoesNotSee(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "src/BUILD.bazel", "# gazelle:exclude lib/Sub/ByParent.cs\n")
	dotFile(t, root, "src/lib/BUILD.bazel", "# gazelle:exclude Sub/Own.cs\n")
	dotFile(t, root, "src/lib/Lib.csproj", "<Project/>\n")
	for _, name := range []string{"In.cs", "Own.cs", "ByParent.cs"} {
		dotFile(t, root, "src/lib/Sub/"+name, "")
	}
	c := &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames, Exts: map[string]any{}}
	ConfigureExcludes(c, "demo", nil)
	found := NewProjectFolders(".csproj", []string{".cs"}, nil).sources(c, "src/lib")
	if found.err != nil || !slices.Equal(found.files, []string{"Sub/In.cs"}) {
		t.Errorf("sources = %q, %v, want Sub/In.cs", found.files, found.err)
	}
}
