package python

import (
	_ "embed"
	"slices"
	"strings"
)

//go:embed stdlib_modules.txt
var stdlibModulesText string

var stdlibModules = func() map[string]struct{} {
	set := make(map[string]struct{})
	for name := range strings.FieldsSeq(stdlibModulesText) {
		set[name] = struct{}{}
	}
	return set
}()

// Why: the site module imports these two itself, and the interpreter's setup decides which file answers.
var siteHooks = []string{"sitecustomize", "usercustomize"}

func IsStdLib(name string) bool {
	if slices.Contains(siteHooks, name) {
		return true
	}
	_, ok := stdlibModules[name]
	return ok
}
