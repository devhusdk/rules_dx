package d

import (
	"path"
	"path/filepath"
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var sourceRoots = common.NewSourceRoots(SupportedExts, nil, isSourceRoot, folderNeeds)

func isSourceRoot(c *config.Config, rel string) bool {
	dub := dubOf(c)
	return dub != nil && slices.Contains(dub.roots, rel)
}

func folderNeeds(dir string, files []string) map[string]map[string]bool {
	parsed := make(map[string]Info, len(files))
	providers := make(map[string]string)
	for _, name := range files {
		if !isSupported(name) {
			continue
		}
		content, err := common.ReadOptional(filepath.Join(dir, filepath.FromSlash(name)))
		if err != nil || content == nil || IsForeign(content) {
			continue
		}
		info, err := Analyze(content)
		if err != nil || info.DefinesMain {
			continue
		}
		module, err := ModuleOf(filepath.Base(dir), name, info.Module)
		if err != nil {
			continue
		}
		parsed[name] = info
		providers[module] = path.Dir(name)
	}
	needs := make(map[string]map[string]bool)
	for name, info := range parsed {
		from := path.Dir(name)
		if needs[from] == nil {
			needs[from] = make(map[string]bool)
		}
		for _, imported := range info.Imports {
			if to, ok := providers[imported]; ok && to != from {
				needs[from][to] = true
			}
		}
	}
	return needs
}
