package common

import (
	"errors"
	"io/fs"
	"os"
	"path"
	"slices"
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

func walkFollow(fsys fs.FS, dir string, open []fs.FileInfo, fn func(name string, dir bool) error) error {
	entries, err := fs.ReadDir(fsys, dir)
	if err != nil {
		return err
	}
	for _, e := range entries {
		name := path.Join(dir, e.Name())
		info, err := followedDir(fsys, name, e)
		if err != nil {
			return err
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

func followedDir(fsys fs.FS, name string, e fs.DirEntry) (fs.FileInfo, error) {
	link := e.Type()&(fs.ModeSymlink|fs.ModeIrregular) != 0
	if !e.IsDir() && !link {
		return nil, nil
	}
	info, err := fs.Stat(fsys, name)
	if err != nil {
		if link {
			return nil, nil
		}
		return nil, err
	}
	if !info.IsDir() {
		return nil, nil
	}
	return info, nil
}
