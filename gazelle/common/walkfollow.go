package common

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

func WalkFollow(fsys fs.FS, root string, fn func(name string, dir bool) error) error {
	info, err := fs.Stat(fsys, root)
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	if !info.IsDir() {
		return nil
	}
	return walkFollow(fsys, root, []fs.FileInfo{info}, fn)
}

func WalkFollowDir(fsys fs.FS, root string, fn func(name string, dir bool) error) error {
	if info, err := fs.Stat(fsys, root); err == nil && !info.IsDir() {
		return fmt.Errorf("%s is not a directory", root)
	}
	return WalkFollow(fsys, root, fn)
}

func walkFollow(fsys fs.FS, dir string, open []fs.FileInfo, fn func(name string, dir bool) error) error {
	entries, err := fs.ReadDir(fsys, dir)
	if err != nil {
		return err
	}
	for _, e := range entries {
		name := path.Join(dir, e.Name())
		info, dangling, err := followedDir(fsys, name, e)
		if err != nil {
			return err
		}
		if dangling {
			continue
		}
		if info == nil {
			if err := fn(name, false); err != nil {
				return err
			}
			continue
		}
		if slices.ContainsFunc(open, func(o fs.FileInfo) bool { return os.SameFile(o, info) }) {
			continue
		}
		err = fn(name, true)
		if errors.Is(err, fs.SkipDir) {
			continue
		}
		if err != nil {
			return err
		}
		if err := walkFollow(fsys, name, append(open, info), fn); err != nil {
			return err
		}
	}
	return nil
}

func followedDir(fsys fs.FS, name string, e fs.DirEntry) (info fs.FileInfo, dangling bool, err error) {
	link := e.Type()&(fs.ModeSymlink|fs.ModeIrregular) != 0
	if !e.IsDir() && !link {
		return nil, false, nil
	}
	info, err = fs.Stat(fsys, name)
	if err != nil {
		if link {
			return nil, true, nil
		}
		return nil, false, err
	}
	if !info.IsDir() {
		return nil, false, nil
	}
	return info, false, nil
}

type SourceTree struct {
	FS       fs.FS
	Config   *config.Config
	Rel      string
	Excludes []string
}

func (t SourceTree) Files(dir string, keep func(name string) bool) ([]string, error) {
	return t.walk(dir, false, keep)
}

func (t SourceTree) Tree(dir string, keep func(name string) bool) ([]string, error) {
	return t.walk(dir, true, keep)
}

func (t SourceTree) walk(dir string, nested bool, keep func(name string) bool) ([]string, error) {
	if _, err := fs.Stat(t.FS, dir); errors.Is(err, fs.ErrNotExist) || t.claimed(dir) {
		return nil, nil
	}
	var files []string
	err := WalkFollowDir(t.FS, dir, func(name string, isDir bool) error {
		if !isDir {
			if keep(name) && !t.Excluded(name) {
				files = append(files, name)
			}
			return nil
		}
		if !nested || strings.HasPrefix(path.Base(name), ".") || t.claimed(name) {
			return fs.SkipDir
		}
		return nil
	})
	return files, err
}

func (t SourceTree) claimed(name string) bool {
	return t.Excluded(name) || HasBuildFile(t.Config, path.Join(t.Rel, name))
}

func (t SourceTree) Excluded(name string) bool {
	full := path.Join(t.Rel, name)
	return slices.ContainsFunc(t.Excludes, func(pattern string) bool {
		matched, _ := path.Match(pattern, full)
		if !matched {
			matched, _ = path.Match(pattern, path.Base(full))
		}
		return matched
	})
}

func OwnedByAncestor(c *config.Config, rel string, treeDirs ...string) bool {
	for dir := rel; dir != "" && dir != "." && !HasBuildFile(c, dir); dir = path.Dir(dir) {
		if slices.Contains(treeDirs, path.Base(dir)) {
			return true
		}
	}
	return false
}

func AppendExcludes(excludes []string, rel string, f *rule.File) []string {
	for _, pattern := range ExcludePatterns(f) {
		excludes = append(excludes, path.Join(rel, pattern))
	}
	return excludes
}

func MatchGlob(pattern, name string) bool {
	return matchSegments(strings.Split(pattern, "/"), strings.Split(name, "/"))
}

func matchSegments(pat, segs []string) bool {
	if len(pat) == 0 {
		return len(segs) == 0
	}
	if pat[0] == "**" {
		for i := 0; i <= len(segs); i++ {
			if matchSegments(pat[1:], segs[i:]) {
				return true
			}
		}
		return false
	}
	if len(segs) == 0 {
		return false
	}
	if ok, _ := path.Match(pat[0], segs[0]); !ok {
		return false
	}
	return matchSegments(pat[1:], segs[1:])
}
