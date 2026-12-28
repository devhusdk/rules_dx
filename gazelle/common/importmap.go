package common

import (
	"path"
	"path/filepath"
	"regexp"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const importMapFile = "importmap.php"

var importMapEntry = regexp.MustCompile(`['"]([^'"\s]+)['"]\s*=>\s*(?:\[|array\s*\()`)

type importMap struct {
	names map[string]bool
	err   error
}

func ImportMapNames(c *config.Config, rel string) (map[string]bool, error) {
	for dir := range Ancestors(rel) {
		if IsFile(c, path.Join(dir, npmManifestFile)) {
			return nil, nil
		}
		file := path.Join(dir, importMapFile)
		if !IsFile(c, file) {
			continue
		}
		read := Cached(c, "importmap", file, func() importMap {
			content, err := ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(file)))
			names := map[string]bool{}
			for _, m := range importMapEntry.FindAllSubmatch(StripIDLComments(content, true), -1) {
				names[string(m[1])] = true
			}
			return importMap{names: names, err: err}
		})
		return read.names, read.err
	}
	return nil, nil
}
