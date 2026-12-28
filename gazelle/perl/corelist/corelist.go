package corelist

import (
	_ "embed"
	"strings"
)

//go:embed corelist.txt
var text string

var modules = func() map[string]struct{} {
	set := make(map[string]struct{})
	for line := range strings.SplitSeq(text, "\n") {
		if line = strings.TrimSpace(line); line != "" {
			set[line] = struct{}{}
		}
	}
	return set
}()

func IsModule(name string) bool {
	_, ok := modules[name]
	return ok
}
