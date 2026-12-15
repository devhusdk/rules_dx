package python

import (
	_ "embed"
	"strings"
)

//go:embed stdlib_modules.txt
var stdlibModulesText string

var stdlibModules = func() map[string]struct{} {
	set := make(map[string]struct{})
	for _, name := range strings.Fields(stdlibModulesText) {
		set[name] = struct{}{}
	}
	return set
}()

func IsStdLib(name string) bool {
	_, ok := stdlibModules[name]
	return ok
}
