package ruby

import (
	_ "embed"
	"strings"
)

//go:embed stdlib.txt
var stdlibText string

//go:embed stdlib_windows.txt
var windowsStdlibText string

var stdlibSet = func() map[string]struct{} {
	set := make(map[string]struct{})
	for line := range strings.SplitSeq(stdlibText+windowsStdlibText+"fiddle/win32", "\n") {
		if line = strings.TrimSpace(line); line != "" {
			set[line] = struct{}{}
		}
	}
	return set
}()

func IsStdLib(spec string) bool {
	_, ok := stdlibSet[spec]
	return ok
}
