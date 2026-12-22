package common

import (
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const dirCacheKey = "dx_dir_cache"

type dirListing struct {
	entries []fs.DirEntry
	err     error
}

type dirCache struct {
	mu     sync.Mutex
	dirs   map[string]dirListing
	claims map[string][]pathClaim
}

func CacheDirs(c *config.Config) {
	if _, ok := c.Exts[dirCacheKey].(*dirCache); !ok {
		c.Exts[dirCacheKey] = &dirCache{dirs: map[string]dirListing{}, claims: map[string][]pathClaim{}}
	}
}

func absPath(c *config.Config, rel string) string {
	return filepath.Join(c.RepoRoot, filepath.FromSlash(rel))
}

func readDir(c *config.Config, rel string) ([]fs.DirEntry, error) {
	d, ok := c.Exts[dirCacheKey].(*dirCache)
	if !ok {
		return os.ReadDir(absPath(c, rel))
	}
	d.mu.Lock()
	defer d.mu.Unlock()
	listing, ok := d.dirs[rel]
	if !ok {
		listing.entries, listing.err = os.ReadDir(absPath(c, rel))
		d.dirs[rel] = listing
	}
	return listing.entries, listing.err
}

func pathKind(c *config.Config, rel string) (exists, dir bool) {
	if _, ok := c.Exts[dirCacheKey].(*dirCache); ok && rel != "" && !strings.Contains(rel, "..") {
		parent, base := path.Split(rel)
		if entries, err := readDir(c, strings.TrimSuffix(parent, "/")); err == nil {
			i, found := slices.BinarySearchFunc(entries, base, func(e fs.DirEntry, name string) int {
				return strings.Compare(e.Name(), name)
			})
			if !found {
				return false, false
			}
			if entries[i].Type()&(fs.ModeSymlink|fs.ModeIrregular) == 0 {
				return true, entries[i].IsDir()
			}
		}
	}
	info, err := os.Stat(absPath(c, rel))
	return err == nil, err == nil && info.IsDir()
}

func IsFile(c *config.Config, rel string) bool {
	exists, dir := pathKind(c, rel)
	return exists && !dir
}

func Exists(c *config.Config, rel string) bool {
	exists, _ := pathKind(c, rel)
	return exists
}

func HasBuildFile(c *config.Config, rel string) bool {
	return slices.ContainsFunc(c.ValidBuildFileNames, func(name string) bool { return IsFile(c, path.Join(rel, name)) })
}

func WalkDir(c *config.Config, rel string, fn fs.WalkDirFunc) error {
	info, err := os.Lstat(absPath(c, rel))
	if err != nil {
		err = fn(rel, nil, err)
	} else {
		err = walkDir(c, rel, fs.FileInfoToDirEntry(info), fn)
	}
	if err == fs.SkipDir || err == fs.SkipAll {
		return nil
	}
	return err
}

func walkDir(c *config.Config, rel string, d fs.DirEntry, fn fs.WalkDirFunc) error {
	if err := fn(rel, d, nil); err != nil || !d.IsDir() {
		if err == fs.SkipDir && d.IsDir() {
			err = nil
		}
		return err
	}
	entries, err := readDir(c, rel)
	if err != nil {
		err = fn(rel, d, err)
		if err != nil {
			if err == fs.SkipDir && d.IsDir() {
				err = nil
			}
			return err
		}
	}
	for _, e := range entries {
		if err := walkDir(c, path.Join(rel, e.Name()), e, fn); err != nil {
			if err == fs.SkipDir {
				break
			}
			return err
		}
	}
	return nil
}
