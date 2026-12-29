package php

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var sourceRoots = common.NewSourceRoots(SupportedExts, treeDirs, isSourceRoot, folderNeeds)

func isSourceRoot(c *config.Config, rel string) bool {
	composer, err := nearestComposerDev(c, rel)
	if err != nil || rel == composer.dir || common.OwnedByAncestor(c, rel, treeDirs...) {
		return false
	}
	return slices.ContainsFunc(slices.Concat(composer.always.folders(), composer.autoload.folders()), func(name string) bool {
		return path.Join(composer.dir, name) == rel
	})
}

func libraryOf(file string) string {
	parts := strings.Split(path.Dir(file), "/")
	i := slices.IndexFunc(parts, func(part string) bool { return slices.Contains(treeDirs, part) })
	if i < 0 {
		return path.Dir(file)
	}
	folder := path.Join(slices.Concat([]string{"."}, parts[:i])...)
	if slices.Contains(testDirs, parts[i]) {
		return folder + supportSuffix
	}
	return folder
}

func folderNeeds(dir string, files []string) map[string]map[string]bool {
	parsed := make(map[string]parsedFile, len(files))
	var tests []string
	for _, name := range files {
		content, err := common.ReadSource(filepath.Join(dir, filepath.FromSlash(name)))
		if err != nil {
			continue
		}
		parsed[name] = parseFile(content)
		if isTestSource(path.Base(name)) && parsed[name].holdsTests() {
			tests = append(tests, name)
		}
	}
	for _, name := range without(tests, usedByOthers(tests, parsed)) {
		delete(parsed, name)
	}
	providers := make(map[string][]string)
	for name, file := range parsed {
		for _, class := range file.declares {
			providers[class] = append(providers[class], libraryOf(name))
		}
	}
	needs := make(map[string]map[string]bool)
	for name, file := range parsed {
		folder := libraryOf(name)
		if needs[folder] == nil {
			needs[folder] = make(map[string]bool)
		}
		for _, class := range file.imports {
			for _, provider := range providers[class] {
				if provider != folder {
					needs[folder][provider] = true
				}
			}
		}
	}
	return needs
}
