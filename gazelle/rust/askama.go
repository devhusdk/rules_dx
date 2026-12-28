package rust

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/pelletier/go-toml/v2"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	askamaCrate  = "askama"
	askamaConfig = "askama.toml"
)

func addAskamaTemplates(c *config.Config, rel string, r *rule.Rule) error {
	files, err := askamaTemplates(c, rel)
	if err != nil {
		return err
	}
	files = append(files, includesOf(r)...)
	slices.Sort(files)
	r.SetPrivateAttr(includesAttr, slices.Compact(files))
	return nil
}

func askamaParseError(file string, err error) error {
	if decode, ok := errors.AsType[*toml.DecodeError](err); ok {
		row, _ := decode.Position()
		return fmt.Errorf("%s:%d: %w", file, row, err)
	}
	return fmt.Errorf("%s: %w", file, err)
}

func askamaTemplates(c *config.Config, rel string) ([]string, error) {
	var settings struct {
		General struct {
			Dirs []string `toml:"dirs"`
		} `toml:"general"`
	}
	var files []string
	content, err := os.ReadFile(filepath.Join(c.RepoRoot, filepath.FromSlash(path.Join(rel, askamaConfig))))
	switch {
	case errors.Is(err, fs.ErrNotExist):
	case err != nil:
		return nil, err
	default:
		if parseErr := toml.Unmarshal(content, &settings); parseErr != nil {
			return nil, askamaParseError(path.Join(rel, askamaConfig), parseErr)
		}
		files = append(files, askamaConfig)
	}
	dirs := settings.General.Dirs
	if dirs == nil {
		dirs = []string{"templates"}
	}
	for _, dir := range dirs {
		if !filepath.IsLocal(dir) {
			continue
		}
		top := path.Join(rel, dir)
		walked := common.WalkDir(c, top, func(name string, entry fs.DirEntry, walkErr error) error {
			switch {
			case errors.Is(walkErr, fs.ErrNotExist) && name == top:
				return nil
			case walkErr != nil:
				return walkErr
			case !entry.IsDir() && !common.Excluded(c, name):
				files = append(files, relativeTo(rel, name))
			}
			return nil
		})
		if walked != nil {
			return nil, walked
		}
	}
	return files, nil
}
