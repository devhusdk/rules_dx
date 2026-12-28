package dispatch

import (
	"io/fs"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/rule"
	"github.com/bazelbuild/rules_go/go/runfiles"

	"github.com/devhusdk/rules_dx/gazelle/common/treetest"
)

func TestFoldersGitIgnores(t *testing.T) {
	gazelle, err := runfiles.Rlocation(os.Getenv("GAZELLE_BINARY"))
	if err != nil {
		t.Fatal(err)
	}
	type files = map[string]string
	const phpMissing = "<?php\n\nuse Missing\\Route;\n\necho Route::has(\"x\");\n"
	for _, tc := range []struct {
		name  string
		files files
		want  []string
	}{
		{
			name: "a folder that .gitignore names gets no BUILD file for any language",
			files: files{
				".gitignore":               "/vendor/\nobj/\n",
				"vendor/acme/src/Lib.php":  phpMissing,
				"vendor/native/one.c":      "int one(void) { return 1; }\n",
				"vendor/bar/package.json":  "{\"name\":\"bar\",\"version\":\"1.0.0\"}\n",
				"vendor/bar/a.js":          "import \"missing\";\n",
				"app/obj/Debug/reload.js":  "export const a = 1;\n",
				"app/main.py":              "print(1)\n",
				"other/vendor/__init__.py": "",
			},
			want: []string{"app: main main_bin", "other/vendor: vendor"},
		},
		{
			name: "a folder whose own .gitignore ignores all it holds gets no BUILD file",
			files: files{
				".venv/.gitignore":                      "*\n",
				".venv/lib/site-packages/a/__init__.py": "import missing\n",
				"storage/views/.gitignore":              "*\n!.gitignore\n",
				"storage/views/abc.php":                 phpMissing,
				"partly/.gitignore":                     "*\n!kept.py\n",
				"partly/kept.py":                        "",
			},
			want: []string{"partly: kept"},
		},
		{
			name: "a BUILD file in an ignored folder stays, and its rules follow the sources",
			files: files{
				".gitignore":                  "/gen/\n",
				"gen/a.py":                    "import missing\n",
				"gen/client/BUILD.bazel":      "",
				"gen/client/client.py":        "",
				"gen/client/deep/BUILD.bazel": "# gazelle:lang dx_dispatch,python\n",
				"gen/client/deep/deep.py":     "",
				"gen/client/deep/one.c":       "int one(void) { return 1; }\n",
				"gen/client/bare/b.py":        "import missing\n",
				"app/main.py":                 "import client\n\nprint(client)\n",
			},
			want: []string{"app: main main_bin", "gen/client: client", "gen/client/deep: deep"},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			treetest.Write(t, root, tc.files)
			treetest.Write(t, root, files{"MODULE.bazel": ""})
			cmd := exec.CommandContext(t.Context(), gazelle, "update", "-repo_root="+root)
			cmd.Dir = root
			if out, runErr := cmd.CombinedOutput(); runErr != nil {
				t.Fatalf("%v\n%s", runErr, out)
			}
			var got []string
			err = fs.WalkDir(os.DirFS(root), ".", func(name string, _ fs.DirEntry, err error) error {
				if err != nil || path.Base(name) != "BUILD.bazel" {
					return err
				}
				file, err := rule.LoadFile(filepath.Join(root, name), "")
				if err != nil {
					return err
				}
				var names []string
				for _, r := range file.Rules {
					if r.Kind() != "starlark_library" {
						names = append(names, r.Name())
					}
				}
				got = append(got, path.Dir(name)+": "+strings.Join(names, " "))
				return nil
			})
			if err != nil {
				t.Fatal(err)
			}
			if !slices.Equal(got, tc.want) {
				t.Errorf("BUILD files: got %q, want %q", got, tc.want)
			}
		})
	}
}
