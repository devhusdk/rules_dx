package fortran

import (
	"path"
	"path/filepath"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const sourceDir = "src"

var sourceRoots = common.NewSourceRoots(SupportedExts, nil, isSourceRoot, folderNeeds)

func isSourceRoot(_ *config.Config, rel string) bool { return path.Base(rel) == sourceDir }

func folderNeeds(dir string, files []string) map[string]map[string]bool {
	parsed := make(map[string]fileFacts, len(files))
	for _, name := range files {
		if !isSupported(name) {
			continue
		}
		full := filepath.Join(dir, filepath.FromSlash(name))
		facts, err := readFacts(filepath.Dir(full), filepath.Base(full))
		if err != nil || facts.program || len(facts.modules) == 0 && IsTestSource(path.Base(name)) {
			continue
		}
		parsed[name] = facts
	}
	providers := make(map[string]string)
	for name, facts := range parsed {
		for _, module := range facts.modules {
			providers[module] = path.Dir(name)
		}
	}
	needs := make(map[string]map[string]bool)
	for name, facts := range parsed {
		from := path.Dir(name)
		if needs[from] == nil {
			needs[from] = make(map[string]bool)
		}
		for _, use := range facts.uses {
			if to, ok := providers[use.name]; ok && to != from {
				needs[from][to] = true
			}
		}
	}
	return needs
}
