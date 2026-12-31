package common

import (
	"errors"
	"io/fs"
	"iter"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"syscall"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const dirCacheKey = "dx_dir_cache"

type dirListing struct {
	entries []fs.DirEntry
	err     error
}

const (
	dirKind     = "dir"
	packageKind = "package"
)

type cacheKey struct{ kind, key string }

type dirCache struct {
	mu     sync.Mutex
	values map[cacheKey]any
}

func CacheDirs(c *config.Config) {
	if _, ok := c.Exts[dirCacheKey].(*dirCache); !ok {
		c.Exts[dirCacheKey] = &dirCache{values: map[cacheKey]any{}}
	}
}

func listingsOf(c *config.Config) *dirCache {
	listings := &dirCache{values: map[cacheKey]any{}}
	if d, ok := c.Exts[dirCacheKey].(*dirCache); ok {
		d.mu.Lock()
		defer d.mu.Unlock()
		for k, value := range d.values {
			if k.kind == dirKind || k.kind == packageKind {
				listings.values[k] = value
			}
		}
	}
	return listings
}

func Cached[V any](c *config.Config, kind, key string, load func() V) V {
	d, ok := c.Exts[dirCacheKey].(*dirCache)
	if !ok {
		return load()
	}
	k := cacheKey{kind, key}
	d.mu.Lock()
	value, ok := d.values[k]
	d.mu.Unlock()
	if ok {
		return MustAs[V](value)
	}
	loaded := load()
	d.mu.Lock()
	d.values[k] = loaded
	d.mu.Unlock()
	return loaded
}

func Parents(rel string) iter.Seq[string] {
	return func(yield func(string) bool) {
		for dir := rel; dir != ""; {
			if dir = path.Dir(dir); dir == "." {
				dir = ""
			}
			if !yield(dir) {
				return
			}
		}
	}
}

func Ancestors(rel string) iter.Seq[string] {
	return func(yield func(string) bool) {
		if yield(rel) {
			Parents(rel)(yield)
		}
	}
}

var WorkspaceFiles = []string{"MODULE.bazel", "REPO.bazel", "WORKSPACE", "WORKSPACE.bazel"}

func StartsWorkspace(c *config.Config, dir string) bool {
	return slices.ContainsFunc(WorkspaceFiles, func(name string) bool { return Exists(c, path.Join(dir, name)) })
}

func NearestDir(c *config.Config, rel, file string) (string, bool) {
	for dir := range Ancestors(rel) {
		if IsFile(c, path.Join(dir, file)) {
			return dir, true
		}
	}
	return "", false
}

func absPath(c *config.Config, rel string) string {
	return filepath.Join(c.RepoRoot, filepath.FromSlash(rel))
}

func readDir(c *config.Config, rel string) ([]fs.DirEntry, error) {
	listing := Cached(c, dirKind, rel, func() dirListing {
		entries, err := os.ReadDir(absPath(c, rel))
		return dirListing{entries, err}
	})
	return listing.entries, listing.err
}

func Folders(c *config.Config, rel string) []string {
	entries, err := readDir(c, rel)
	if err != nil {
		return nil
	}
	var names []string
	for _, entry := range entries {
		if _, dir, kindErr := pathKind(c, path.Join(rel, entry.Name())); kindErr == nil && dir {
			names = append(names, entry.Name())
		}
	}
	return names
}

func pathKind(c *config.Config, rel string) (exists, dir bool, err error) {
	if _, ok := c.Exts[dirCacheKey].(*dirCache); ok && rel != "" && !strings.Contains(rel, "..") {
		parent, base := path.Split(rel)
		if entries, listErr := readDir(c, strings.TrimSuffix(parent, "/")); listErr == nil {
			i, found := slices.BinarySearchFunc(entries, base, func(e fs.DirEntry, name string) int {
				return strings.Compare(e.Name(), name)
			})
			if !found {
				return false, false, nil
			}
			if entries[i].Type()&(fs.ModeSymlink|fs.ModeIrregular) == 0 {
				return true, entries[i].IsDir(), nil
			}
		}
	}
	return statKind(absPath(c, rel))
}

func statKind(abs string) (exists, dir bool, err error) {
	info, err := os.Stat(abs)
	if err == nil {
		return true, info.IsDir(), nil
	}
	if _, linkErr := os.Lstat(abs); errors.Is(linkErr, fs.ErrNotExist) || errors.Is(linkErr, syscall.ENOTDIR) {
		return false, false, nil
	}
	return false, false, err
}

func IsFile(c *config.Config, rel string) bool {
	exists, dir, err := pathKind(c, rel)
	return err == nil && exists && !dir
}

// Why: rel can be any text from a source file, and the system refuses some of it, such as a very long name. So each name is looked for in the listing of its folder.
func FindFile(c *config.Config, rel string) (bool, error) {
	exists, dir, err := findKind(c, rel)
	return exists && !dir, err
}

func findKind(c *config.Config, rel string) (exists, dir bool, err error) {
	parent := path.Dir(rel)
	if parent == "." {
		parent = ""
	} else if _, inside, parentErr := findKind(c, parent); parentErr != nil || !inside {
		return false, false, parentErr
	}
	entries, err := readDir(c, parent)
	if err != nil || !slices.ContainsFunc(entries, func(e fs.DirEntry) bool { return e.Name() == path.Base(rel) }) {
		return false, false, err
	}
	return pathKind(c, rel)
}

func isMissing(c *config.Config, rel string) bool {
	exists, _, err := pathKind(c, rel)
	return err == nil && !exists
}

var errDirectory = errors.New("is a directory")

func HasManifest(c *config.Config, rel string) (bool, error) {
	exists, dir, err := pathKind(c, rel)
	if dir {
		err = errDirectory
	}
	if err != nil {
		return false, &ManifestError{Path: rel, Err: err}
	}
	return exists, nil
}

var ErrNotRegular = errors.New("not a regular file")

func regular(mode fs.FileMode) bool {
	return mode&(fs.ModeDir|fs.ModeNamedPipe|fs.ModeSocket|fs.ModeDevice) == 0
}

func CheckRegular(name string) error {
	info, err := os.Stat(name)
	if err == nil && !regular(info.Mode()) {
		return &fs.PathError{Op: "open", Path: name, Err: ErrNotRegular}
	}
	return err
}

func RegularFile(name string) bool { return CheckRegular(name) == nil }

func Exists(c *config.Config, rel string) bool {
	exists, _, err := pathKind(c, rel)
	return err == nil && exists
}

func FilesWithExt(c *config.Config, rel, ext string) []string {
	entries, err := readDir(c, rel)
	if err != nil {
		return nil
	}
	var names []string
	for _, entry := range entries {
		if !entry.IsDir() && strings.HasSuffix(entry.Name(), ext) {
			names = append(names, entry.Name())
		}
	}
	return names
}

func HasFileWithExt(c *config.Config, rel, ext string) bool {
	return len(FilesWithExt(c, rel, ext)) > 0
}

func HasBuildFile(c *config.Config, rel string) bool {
	return slices.ContainsFunc(c.ValidBuildFileNames, func(name string) bool { return IsFile(c, path.Join(rel, name)) })
}

func MarkPackage(c *config.Config, rel string) {
	if d, ok := c.Exts[dirCacheKey].(*dirCache); ok {
		d.mu.Lock()
		d.values[cacheKey{packageKind, rel}] = true
		d.mu.Unlock()
	}
}

func IsPackage(c *config.Config, rel string) bool {
	return HasBuildFile(c, rel) || markedPackage(c, rel)
}

func BazelPackage(c *config.Config, rel string) bool {
	return IsFile(c, path.Join(rel, "BUILD.bazel")) || IsFile(c, path.Join(rel, "BUILD")) || markedPackage(c, rel)
}

func markedPackage(c *config.Config, rel string) bool {
	return Cached(c, packageKind, rel, func() bool { return false })
}

func WalkDir(c *config.Config, rel string, fn fs.WalkDirFunc) error {
	info, err := os.Lstat(absPath(c, rel))
	if err != nil {
		err = fn(rel, nil, err)
	} else {
		err = walkDir(c, rel, fs.FileInfoToDirEntry(info), fn)
	}
	if errors.Is(err, fs.SkipDir) || errors.Is(err, fs.SkipAll) {
		return nil
	}
	return err
}

func walkDir(c *config.Config, rel string, d fs.DirEntry, fn fs.WalkDirFunc) error {
	if err := fn(rel, d, nil); err != nil || !d.IsDir() {
		if errors.Is(err, fs.SkipDir) && d.IsDir() {
			err = nil
		}
		return err
	}
	entries, err := readDir(c, rel)
	if err != nil {
		err = fn(rel, d, err)
		if err != nil {
			if errors.Is(err, fs.SkipDir) && d.IsDir() {
				err = nil
			}
			return err
		}
	}
	for _, e := range entries {
		if walkErr := walkDir(c, path.Join(rel, e.Name()), e, fn); walkErr != nil {
			if errors.Is(walkErr, fs.SkipDir) {
				break
			}
			return walkErr
		}
	}
	return nil
}

func OwnsFile(args language.GenerateArgs, file string) bool {
	if !IsFile(args.Config, path.Join(args.Rel, file)) {
		return false
	}
	for dir := path.Dir(file); dir != "."; dir = path.Dir(dir) {
		if dir == ".." || HasBuildFile(args.Config, path.Join(args.Rel, dir)) {
			return false
		}
	}
	return true
}
