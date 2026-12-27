package common

import (
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type StaleRules struct {
	Kinds map[string]rule.KindInfo
	Owns  func(args language.GenerateArgs) func(*rule.Rule) bool
}

var staleScripts = make(map[string]StaleRules)

func RegisterStaleScripts(languageName string, stale StaleRules) {
	registryMu.Lock()
	defer registryMu.Unlock()
	staleScripts[languageName] = stale
}

func staleWebRules(kind string) (languageName string, stale StaleRules, found bool) {
	if component, library := strings.CutSuffix(kind, "_library"); library && slices.Contains(componentExts, "."+component) {
		return component, StaleRules{
			Kinds: map[string]rule.KindInfo{kind: LibraryKindInfo()},
			Owns:  func(args language.GenerateArgs) func(*rule.Rule) bool { return singleFileOwns(args, nil) },
		}, true
	}
	registryMu.Lock()
	defer registryMu.Unlock()
	for name, scripts := range staleScripts {
		if _, ok := scripts.Kinds[kind]; ok {
			return name, scripts, true
		}
	}
	return "", StaleRules{}, false
}

// Why: a renamed file can change its language, and the language that deletes the old target may run later.
func goesInOtherWebLanguage(args language.GenerateArgs, own map[string]rule.KindInfo, r *rule.Rule) bool {
	if _, mine := own[r.Kind()]; mine {
		return false
	}
	name, other, found := staleWebRules(r.Kind())
	if !found || !generatesFor(args, name) {
		return false
	}
	return staleRule(args, other.Kinds, other.Owns(args))(r)
}

func generatesFor(args language.GenerateArgs, languageName string) bool {
	return args.Config == nil || len(args.Config.Langs) == 0 || slices.Contains(args.Config.Langs, languageName)
}
