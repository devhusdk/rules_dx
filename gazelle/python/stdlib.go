package python

import (
	_ "embed"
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

func IsStdLib(name string) bool {
	_, ok := stdlibModules[name]
	return ok
}
