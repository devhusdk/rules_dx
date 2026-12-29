package common

import (
	"path"
	"slices"
	"strconv"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var moveTargets = map[string]string{}

var testNamePrefixes = []string{"test_", "spec_"}

var identifierSafe = strings.NewReplacer("-", "_", ".", "_")

func FreeTarget(c *config.Config, file, target string) string {
	free := func(candidate string) bool {
		claimant, claimed := moveTargets[path.Join(c.RepoRoot, candidate)]
		if claimed {
			return claimant == file
		}
		return candidate == file || !IsFile(c, candidate)
	}
	claim := func(candidate string) string {
		moveTargets[path.Join(c.RepoRoot, candidate)] = file
		return candidate
	}
	if free(target) {
		return claim(target)
	}
	folders := strings.Split(path.Dir(file), "/")
	qualifier := ""
	for _, folder := range slices.Backward(folders) {
		if folder == "." {
			continue
		}
		qualifier = strings.TrimSuffix(identifierSafe.Replace(folder)+"_"+qualifier, "_")
		if candidate := qualifiedTarget(target, qualifier); free(candidate) {
			return claim(candidate)
		}
	}
	for n := 2; ; n++ {
		if candidate := qualifiedTarget(target, strconv.Itoa(n)); free(candidate) {
			return claim(candidate)
		}
	}
}

func qualifiedTarget(target, qualifier string) string {
	base := path.Base(target)
	for _, prefix := range testNamePrefixes {
		if rest, ok := strings.CutPrefix(base, prefix); ok {
			return path.Join(path.Dir(target), prefix+qualifier+"_"+rest)
		}
	}
	return path.Join(path.Dir(target), qualifier+"_"+base)
}
