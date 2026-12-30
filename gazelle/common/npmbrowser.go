package common

import (
	"encoding/json"
	"path"
	"path/filepath"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

// Why: a bundler loads the file that the package.json "browser" object names in place of a source, and no import says so.
func browserReplacements(c *config.Config, dir, name string) ([]ImportRef, error) {
	owner := OwningPackageJSON(c, dir)
	if owner == "" {
		return nil, nil
	}
	manifest, err := readPackageJSON(c, owner)
	if err != nil {
		return nil, err
	}
	var replaced map[string]any
	if json.Unmarshal(manifest.Browser, &replaced) != nil {
		return nil, nil
	}
	root := path.Dir(owner)
	file := path.Join(dir, path.Base(name))
	var specs []string
	for key, value := range replaced {
		target, ok := value.(string)
		if !ok || !strings.HasPrefix(key, ".") {
			continue
		}
		if replacedFile := path.Join(root, key); replacedFile != file && replacedFile != strings.TrimSuffix(file, path.Ext(file)) {
			continue
		}
		if local := path.Join(root, target); strings.HasPrefix(target, ".") || IsFile(c, local) {
			rel, relErr := filepath.Rel(filepath.FromSlash(path.Join(".", dir)), filepath.FromSlash(local))
			if relErr != nil {
				return nil, relErr
			}
			if target = filepath.ToSlash(rel); !strings.HasPrefix(target, ".") {
				target = "./" + target
			}
		}
		specs = append(specs, target)
	}
	return parseRefs(nil, dir, func(_ []byte, add func(ImportRef)) {
		for _, spec := range specs {
			add(ImportRef{Spec: spec, Optional: true})
		}
	}), nil
}
