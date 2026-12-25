package common

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"

	"github.com/devhusdk/rules_dx/gazelle/common/linktest"
)

func dirFixture(t *testing.T) string {
	t.Helper()
	root := t.TempDir()
	for _, rel := range []string{"pkg/a.txt", "pkg/sub/b.txt", "pkg/sub/BUILD.bazel", "pkg/deep/x/c.txt", "plain"} {
		p := filepath.Join(root, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for link, target := range map[string]string{"pkg/to_file": "a.txt", "pkg/to_dir": "deep", "pkg/broken": "missing", "linked": "pkg"} {
		linktest.Link(t, target, filepath.Join(root, filepath.FromSlash(link)))
	}
	return root
}

func cachedConfig(root string) *config.Config {
	c := &config.Config{RepoRoot: root, Exts: map[string]any{}}
	CacheDirs(c)
	return c
}

func TestPathKindMatchesStat(t *testing.T) {
	root := dirFixture(t)
	c := cachedConfig(root)
	rels := []string{"", "pkg", "pkg/a.txt", "pkg/sub", "pkg/missing", "pkg/to_file", "pkg/to_dir", "pkg/broken", "linked", "linked/a.txt", "linked/sub/b.txt", "plain", "plain/x", "gone/x", "pkg/../plain", "pkg/sub/BUILD.bazel"}
	for _, rel := range rels {
		info, err := os.Stat(filepath.Join(root, filepath.FromSlash(rel)))
		wantExists := err == nil
		wantFile := err == nil && !info.IsDir()
		if got := Exists(c, rel); got != wantExists {
			t.Errorf("Exists(%q) = %v, want %v", rel, got, wantExists)
		}
		if got := IsFile(c, rel); got != wantFile {
			t.Errorf("IsFile(%q) = %v, want %v", rel, got, wantFile)
		}
	}
}

func TestHasBuildFile(t *testing.T) {
	root := t.TempDir()
	for _, rel := range []string{"BUILD.bazel", "bazel/BUILD.bazel", "plain/BUILD", "dir/BUILD/notes.txt", "dir/BUILD.bazel/notes.txt", "none/notes.txt"} {
		p := filepath.Join(root, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	linktest.Link(t, "plain", filepath.Join(root, "linked"))
	for _, tc := range []struct {
		names []string
		want  map[string]bool
	}{
		{config.DefaultValidBuildFileNames, map[string]bool{"": true, "bazel": true, "plain": true, "linked": true, "dir": false, "none": false, "gone": false}},
		{[]string{"BUILD"}, map[string]bool{"": false, "bazel": false, "plain": true, "linked": true, "dir": false}},
	} {
		uncached := &config.Config{RepoRoot: root, ValidBuildFileNames: tc.names}
		cached := cachedConfig(root)
		cached.ValidBuildFileNames = tc.names
		for rel, want := range tc.want {
			if got := HasBuildFile(uncached, rel); got != want {
				t.Errorf("HasBuildFile(%q) with %v = %v, want %v", rel, tc.names, got, want)
			}
			if got := HasBuildFile(cached, rel); got != want {
				t.Errorf("cached HasBuildFile(%q) with %v = %v, want %v", rel, tc.names, got, want)
			}
		}
	}
}

func TestPathKindSeesFilesAddedBetweenRuns(t *testing.T) {
	root := dirFixture(t)
	if IsFile(cachedConfig(root), "pkg/new.txt") {
		t.Fatal("IsFile(pkg/new.txt) = true before it exists")
	}
	if err := os.WriteFile(filepath.Join(root, "pkg", "new.txt"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	if !IsFile(cachedConfig(root), "pkg/new.txt") {
		t.Error("a fresh run does not see pkg/new.txt")
	}
	if !IsFile(&config.Config{RepoRoot: root}, "pkg/new.txt") {
		t.Error("an uncached config does not see pkg/new.txt")
	}
}

type walkStep struct {
	name string
	dir  bool
	err  bool
}

func stdlibWalk(t *testing.T, root, rel string, skip func(string) bool) []walkStep {
	t.Helper()
	var steps []walkStep
	start := filepath.Join(root, filepath.FromSlash(rel))
	err := filepath.WalkDir(start, func(p string, d fs.DirEntry, err error) error {
		name, relErr := filepath.Rel(root, p)
		if relErr != nil {
			return relErr
		}
		name = filepath.ToSlash(name)
		if name == "." {
			name = ""
		}
		steps = append(steps, walkStep{name, d != nil && d.IsDir(), err != nil})
		if err != nil {
			return nil
		}
		if d.IsDir() && skip(name) {
			return fs.SkipDir
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return steps
}

func dxWalk(t *testing.T, c *config.Config, rel string, skip func(string) bool) []walkStep {
	t.Helper()
	var steps []walkStep
	err := WalkDir(c, rel, func(name string, d fs.DirEntry, err error) error {
		steps = append(steps, walkStep{name, d != nil && d.IsDir(), err != nil})
		if err != nil {
			return nil
		}
		if d.IsDir() && skip(name) {
			return fs.SkipDir
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	return steps
}

func TestWalkDirMatchesStdlib(t *testing.T) {
	root := dirFixture(t)
	skipPackages := func(name string) bool {
		_, err := os.Stat(filepath.Join(root, filepath.FromSlash(name), "BUILD.bazel"))
		return err == nil
	}
	none := func(string) bool { return false }
	for _, rel := range []string{"", "pkg", "pkg/deep", "linked", "plain", "gone"} {
		for name, skip := range map[string]func(string) bool{"none": none, "packages": skipPackages} {
			want := stdlibWalk(t, root, rel, skip)
			for _, c := range []*config.Config{{RepoRoot: root}, cachedConfig(root)} {
				if got := dxWalk(t, c, rel, skip); !slices.Equal(got, want) {
					t.Errorf("WalkDir(%q, skip=%s) = %v, want %v", rel, name, got, want)
				}
			}
		}
	}
}

func TestWalkDirStops(t *testing.T) {
	root := dirFixture(t)
	c := cachedConfig(root)
	var seen []string
	err := WalkDir(c, "pkg", func(name string, d fs.DirEntry, err error) error {
		seen = append(seen, name)
		if name == "pkg/broken" {
			return fs.SkipAll
		}
		return nil
	})
	if err != nil || seen[len(seen)-1] != "pkg/broken" {
		t.Errorf("SkipAll: err=%v seen=%v", err, seen)
	}
	boom := errors.New("boom")
	if walkErr := WalkDir(c, "pkg", func(string, fs.DirEntry, error) error { return boom }); !errors.Is(walkErr, boom) {
		t.Errorf("callback error = %v, want %v", walkErr, boom)
	}
}

func TestParentsAndAncestors(t *testing.T) {
	for rel, want := range map[string][]string{"": nil, "a": {""}, "a/b/c": {"a/b", "a", ""}} {
		if got := slices.Collect(Parents(rel)); !slices.Equal(got, want) {
			t.Errorf("Parents(%q) = %q, want %q", rel, got, want)
		}
		if got := slices.Collect(Ancestors(rel)); !slices.Equal(got, append([]string{rel}, want...)) {
			t.Errorf("Ancestors(%q) = %q, want %q and its parents", rel, got, rel)
		}
	}
	for dir := range Ancestors("a/b") {
		if dir == "a" {
			break
		}
	}
}

func TestCachedLoadsOncePerRun(t *testing.T) {
	for name, tc := range map[string]struct {
		c    *config.Config
		want int
	}{"cached": {cachedConfig(t.TempDir()), 2}, "uncached": {&config.Config{}, 3}} {
		loads := 0
		for _, key := range []string{"a", "b", "a"} {
			got := Cached(tc.c, "kind", key, func() string { loads++; return key })
			if got != key {
				t.Errorf("%s: Cached(%q) = %q", name, key, got)
			}
		}
		if loads != tc.want {
			t.Errorf("%s: %d loads, want %d", name, loads, tc.want)
		}
	}
}

func TestOnlyFoldersPipesSocketsAndDevicesAreNotRegular(t *testing.T) {
	for _, tc := range []struct {
		name string
		mode fs.FileMode
		want bool
	}{
		{"file", 0o644, true},
		{"Windows reparse point such as a cloud placeholder", fs.ModeIrregular, true},
		{"folder", fs.ModeDir, false},
		{"pipe", fs.ModeNamedPipe, false},
		{"socket", fs.ModeSocket, false},
		{"block device", fs.ModeDevice, false},
		{"character device", fs.ModeDevice | fs.ModeCharDevice, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := regular(tc.mode); got != tc.want {
				t.Errorf("regular(%v) = %v, want %v", tc.mode, got, tc.want)
			}
		})
	}
}
