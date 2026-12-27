package python

import (
	_ "embed"
	"slices"
	"strings"
)

//go:embed stdlib_modules.txt
var stdlibModulesText string

//go:embed stdlib_newer_modules.txt
var newerStdlibModulesText string

var stdlibModules = moduleSet(stdlibModulesText)

// Why: the pinned interpreter lacks these, so a local or locked module of the same name must still give a dep.
var newerStdlibModules = moduleSet(newerStdlibModulesText)

func moduleSet(names string) map[string]struct{} {
	set := make(map[string]struct{})
	for name := range strings.FieldsSeq(names) {
		set[name] = struct{}{}
	}
	return set
}

func addedToStdLibLater(name string) bool {
	_, ok := newerStdlibModules[name]
	return ok
}

// Why: the site module imports these two itself, and the interpreter's setup decides which file answers.
var siteHooks = []string{"sitecustomize", "usercustomize"}

func IsStdLib(name string) bool {
	if slices.Contains(siteHooks, name) {
		return true
	}
	_, ok := stdlibModules[name]
	return ok
}
