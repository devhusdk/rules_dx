package ruby

import (
	"path"
	"path/filepath"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var sourceRoots = common.NewSourceRoots(SupportedExts, nil, isLibFolder, folderNeeds)

func isLibFolder(_ *config.Config, rel string) bool { return path.Base(rel) == "lib" }

func folderNeeds(dir string, files []string) map[string]map[string]bool {
	required := make(map[string][]string)
	folders := make(map[string]string)
	for _, name := range files {
		if !isSupported(name) || IsTestSource(path.Base(filepath.ToSlash(dir)), name) {
			continue
		}
		content, err := common.ReadSource(filepath.Join(dir, filepath.FromSlash(name)))
		if err != nil {
			continue
		}
		required[name] = requiredFiles(content, path.Dir(name))
		folders[strings.TrimSuffix(name, path.Ext(name))] = path.Dir(name)
	}
	needs := make(map[string]map[string]bool)
	for name, ids := range required {
		from := path.Dir(name)
		if needs[from] == nil {
			needs[from] = make(map[string]bool)
		}
		for _, id := range ids {
			if to, ok := folders[strings.TrimPrefix(id, "//")]; ok && to != from {
				needs[from][to] = true
			}
		}
	}
	return needs
}
