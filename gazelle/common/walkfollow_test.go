package common

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/devhusdk/rules_dx/gazelle/common/linktest"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

type junctionFS struct{ fs.FS }

func (j junctionFS) Stat(name string) (fs.FileInfo, error) { return fs.Stat(j.FS, name) }

func (j junctionFS) ReadDir(name string) ([]fs.DirEntry, error) {
	entries, err := fs.ReadDir(j.FS, name)
	for i, e := range entries {
		if e.Type()&fs.ModeSymlink != 0 {
			entries[i] = junctionEntry{e}
		}
	}
	return entries, err
}

type junctionEntry struct{ fs.DirEntry }

func (junctionEntry) IsDir() bool { return false }

func (junctionEntry) Type() fs.FileMode { return fs.ModeIrregular }

type danglingFS struct {
	fs.FS
	dir, name string
}

func (d danglingFS) ReadDir(name string) ([]fs.DirEntry, error) {
	entries, err := fs.ReadDir(d.FS, name)
	if err != nil || name != d.dir {
		return entries, err
	}
	entries = append(entries, danglingEntry(d.name))
	slices.SortFunc(entries, func(a, b fs.DirEntry) int { return strings.Compare(a.Name(), b.Name()) })
	return entries, nil
}

type danglingEntry string

func (e danglingEntry) Name() string { return string(e) }

func (danglingEntry) IsDir() bool { return false }

func (danglingEntry) Type() fs.FileMode { return fs.ModeSymlink }

func (danglingEntry) Info() (fs.FileInfo, error) { return nil, fs.ErrNotExist }

func linkedTree(t *testing.T) string {
	t.Helper()
	root := t.TempDir()
	for _, name := range []string{"shared/deep/z.txt", "other/f.txt", "pkg/src/a.txt", "pkg/src/sub/b.txt"} {
		p := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for link, target := range map[string]string{
		"pkg/src/loop":   ".",
		"pkg/src/sub/up": "..",
		"pkg/src/ext":    "../../shared",
		"shared/inner":   "../other",
		"shared/back":    "../pkg/src",
	} {
		linktest.Link(t, filepath.FromSlash(target), filepath.Join(root, filepath.FromSlash(link)))
	}
	return root
}

func walked(t *testing.T, fsys fs.FS, root string, skip string) []string {
	t.Helper()
	var got []string
	err := WalkFollow(fsys, root, func(name string, dir bool) error {
		if dir {
			got = append(got, name+"/")
			if name == skip {
				return fs.SkipDir
			}
			return nil
		}
		got = append(got, name)
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return got
}

func TestWalkFollowEntersLinkedDirectoriesAndStopsOnLoops(t *testing.T) {
	root := linkedTree(t)
	for name, fsys := range map[string]fs.FS{
		"symlinks":  os.DirFS(filepath.Join(root, "pkg")),
		"junctions": junctionFS{os.DirFS(filepath.Join(root, "pkg"))},
	} {
		t.Run(name, func(t *testing.T) {
			want := []string{
				"src/a.txt",
				"src/ext/",
				"src/ext/deep/",
				"src/ext/deep/z.txt",
				"src/ext/inner/",
				"src/ext/inner/f.txt",
				"src/sub/",
				"src/sub/b.txt",
			}
			if got := walked(t, fsys, "src", ""); !reflect.DeepEqual(got, want) {
				t.Errorf("walk = %v, want %v", got, want)
			}
		})
	}
}

func TestWalkFollowFromLinkedRootStopsAtTheRootThroughNestedLinks(t *testing.T) {
	root := linkedTree(t)
	want := []string{
		"src/ext/back/",
		"src/ext/back/a.txt",
		"src/ext/back/sub/",
		"src/ext/back/sub/b.txt",
		"src/ext/deep/",
		"src/ext/deep/z.txt",
		"src/ext/inner/",
		"src/ext/inner/f.txt",
	}
	if got := walked(t, junctionFS{os.DirFS(filepath.Join(root, "pkg"))}, "src/ext", ""); !reflect.DeepEqual(got, want) {
		t.Errorf("walk = %v, want %v", got, want)
	}
}

func TestWalkFollowSkipDirSkipsALinkedDirectory(t *testing.T) {
	root := linkedTree(t)
	want := []string{"src/a.txt", "src/ext/", "src/sub/", "src/sub/b.txt"}
	if got := walked(t, os.DirFS(filepath.Join(root, "pkg")), "src", "src/ext"); !reflect.DeepEqual(got, want) {
		t.Errorf("walk = %v, want %v", got, want)
	}
}

func TestWalkFollowMissingRootIsEmpty(t *testing.T) {
	if got := walked(t, os.DirFS(t.TempDir()), "src", ""); len(got) != 0 {
		t.Errorf("walk = %v, want nothing", got)
	}
}

func TestWalkFollowFileRootIsEmpty(t *testing.T) {
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "src"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	if got := walked(t, os.DirFS(dir), "src", ""); len(got) != 0 {
		t.Errorf("walk = %v, want nothing", got)
	}
}

func TestWalkFollowSkipsDanglingLinks(t *testing.T) {
	root := linkedTree(t)
	dangling := danglingFS{os.DirFS(filepath.Join(root, "pkg")), "src/sub", "gone.txt"}
	for name, fsys := range map[string]fs.FS{
		"symlinks":  dangling,
		"junctions": junctionFS{dangling},
	} {
		t.Run(name, func(t *testing.T) {
			want := []string{"src/a.txt", "src/ext/", "src/sub/", "src/sub/b.txt"}
			if got := walked(t, fsys, "src", "src/ext"); !reflect.DeepEqual(got, want) {
				t.Errorf("walk = %v, want %v", got, want)
			}
		})
	}
}

func TestWalkFollowSkipsPipesSocketsAndDevices(t *testing.T) {
	fsys := fstest.MapFS{"src/a.txt": {}}
	for name, mode := range map[string]fs.FileMode{"pipe": fs.ModeNamedPipe, "socket": fs.ModeSocket, "device": fs.ModeDevice | fs.ModeCharDevice} {
		fsys["src/"+name] = &fstest.MapFile{Mode: mode}
	}
	fsys["src/placeholder"] = &fstest.MapFile{Mode: fs.ModeIrregular}
	if got, want := walked(t, fsys, "src", ""), []string{"src/a.txt", "src/placeholder"}; !reflect.DeepEqual(got, want) {
		t.Errorf("walk = %v, want %v", got, want)
	}
}

func TestWalkFollowReturnsCallbackErrors(t *testing.T) {
	root := linkedTree(t)
	stop := errors.New("stop")
	err := WalkFollow(os.DirFS(filepath.Join(root, "pkg")), "src", func(name string, _ bool) error {
		if name == "src/ext/inner/f.txt" {
			return stop
		}
		return nil
	})
	if !errors.Is(err, stop) {
		t.Errorf("err = %v, want %v", err, stop)
	}
}

func sourceTreeRepo(t *testing.T) *config.Config {
	t.Helper()
	root := t.TempDir()
	for _, file := range []string{
		"pkg/lib/a.src",
		"pkg/lib/b.txt",
		"pkg/lib/gen.src",
		"pkg/lib/.cache/c.src",
		"pkg/lib/skipped/d.src",
		"pkg/lib/sub/e.src",
		"pkg/lib/nested/BUILD.bazel",
		"pkg/lib/nested/f.src",
		"own/lib/BUILD.bazel",
		"own/lib/g.src",
	} {
		full := filepath.Join(root, file)
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return &config.Config{RepoRoot: root, ValidBuildFileNames: []string{"BUILD.bazel", "BUILD"}}
}

func TestSourceTreeListsOnlyFilesOfThePackage(t *testing.T) {
	c := sourceTreeRepo(t)
	file, err := rule.LoadData("BUILD.bazel", "", []byte("# gazelle:exclude pkg/lib/skipped\n# gazelle:exclude **/gen.*\n"))
	if err != nil {
		t.Fatal(err)
	}
	c.Exts = map[string]any{}
	ConfigureExcludes(c, "", file)
	isSource := func(name string) bool { return strings.HasSuffix(name, ".src") }
	for name, tc := range map[string]struct {
		rel, dir string
		list     func(SourceTree, string, func(string) bool) ([]string, error)
		want     []string
	}{
		"tree":           {"pkg", "lib", SourceTree.Tree, []string{"lib/a.src", "lib/sub/e.src"}},
		"files":          {"pkg", "lib", SourceTree.Files, []string{"lib/a.src"}},
		"missing":        {"pkg", "t", SourceTree.Tree, nil},
		"file":           {"pkg/lib", "a.src", SourceTree.Tree, nil},
		"nested package": {"own", "lib", SourceTree.Tree, nil},
		"excluded root":  {"pkg/lib", "skipped", SourceTree.Tree, nil},
	} {
		t.Run(name, func(t *testing.T) {
			tree := SourceTree{FS: os.DirFS(filepath.Join(c.RepoRoot, tc.rel)), Config: c, Rel: tc.rel}
			got, listErr := tc.list(tree, tc.dir, isSource)
			if listErr != nil || !slices.Equal(got, tc.want) {
				t.Errorf("got %v, %v, want %v", got, listErr, tc.want)
			}
		})
	}
}

func TestOwnedByAncestor(t *testing.T) {
	c := sourceTreeRepo(t)
	for rel, want := range map[string]bool{
		"":                   false,
		"pkg":                false,
		"pkg/lib":            true,
		"pkg/lib/sub":        true,
		"pkg/lib/nested":     false,
		"pkg/lib/nested/lib": true,
		"own/lib":            false,
		"own/lib/deeper":     false,
	} {
		if got := OwnedByAncestor(c, rel, "lib", "t"); got != want {
			t.Errorf("OwnedByAncestor(%q) = %v, want %v", rel, got, want)
		}
	}
}

func TestWalkFollowSkipsBazelConvenienceLinks(t *testing.T) {
	dir := t.TempDir()
	repo := filepath.Join(dir, "repo")
	for _, name := range []string{"repo/own/a.go", "base/execroot/_main/copy.go", "shared/b.go"} {
		file := filepath.Join(dir, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(file, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for link, target := range map[string]string{"bazel-repo": "base/execroot/_main", "bazel-shared": "shared", "vendored": "base/execroot/_main"} {
		linktest.Link(t, filepath.Join(dir, filepath.FromSlash(target)), filepath.Join(repo, link))
	}
	want := []string{"bazel-shared/", "bazel-shared/b.go", "own/", "own/a.go", "vendored/", "vendored/copy.go"}
	if got := walked(t, os.DirFS(repo), ".", ""); !slices.Equal(got, want) {
		t.Errorf("WalkFollow listed %q, want %q", got, want)
	}
}
