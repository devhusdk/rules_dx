package golang

import (
	_ "embed"
	"strings"
)

//go:embed stdlib_packages.txt
var stdlibPackagesText string

var stdlibPackages = func() map[string]struct{} {
	set := make(map[string]struct{})
	for path := range strings.FieldsSeq(stdlibPackagesText) {
		set[path] = struct{}{}
	}
	return set
}()

func IsStdLib(path string) bool {
	_, ok := stdlibPackages[path]
	return ok
}
