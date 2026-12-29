package haskell

import (
	"path"
	"path/filepath"
	"unicode"
	"unicode/utf8"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var sourceRoots = common.NewSourceRoots(SupportedExts, nil, isSourceRoot, folderNeeds)

func isSourceRoot(c *config.Config, rel string) bool {
	first, _ := utf8.DecodeRuneInString(path.Base(rel))
	return rel == "" || !unicode.IsUpper(first) || common.HasFileWithExt(c, rel, cabalExt)
}

func folderNeeds(dir string, files []string) map[string]map[string]bool {
	parsed := make(map[string]common.ParsedSource)
	imported := make(map[string]bool)
	var drivers []string
	for _, name := range files {
		if !isSupported(name) {
			continue
		}
		content, err := common.ReadSource(filepath.Join(dir, filepath.FromSlash(name)))
		if err != nil {
			continue
		}
		parsed[name] = Parse(content)
		if IsTestSource(name) && discoverRe.Match(content) {
			drivers = append(drivers, name)
		}
		for _, module := range parsed[name].Imports {
			imported[module] = true
		}
	}
	providers := make(map[string][]string)
	unit := func(name string) string {
		if src := parsed[name]; (src.Main || IsTestSource(name)) && !imported[common.MustAs[string](src.Facts)] {
			return name
		}
		return path.Dir(name)
	}
	for name, src := range parsed {
		module := common.MustAs[string](src.Facts)
		providers[module] = append(providers[module], unit(name))
	}
	needs := make(map[string]map[string]bool)
	for name, src := range parsed {
		from := unit(name)
		for _, module := range src.Imports {
			for _, provider := range providers[module] {
				if provider != from {
					addNeed(needs, from, provider)
				}
			}
		}
	}
	for _, driver := range drivers {
		for _, spec := range discoveredSpecs(driver, files) {
			if from, to := unit(driver), unit(spec); from != to {
				addNeed(needs, from, to)
				addNeed(needs, to, from)
			}
		}
	}
	return needs
}

func addNeed(needs map[string]map[string]bool, from, to string) {
	if needs[from] == nil {
		needs[from] = make(map[string]bool)
	}
	needs[from][to] = true
}
