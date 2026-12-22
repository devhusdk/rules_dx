package protobuf

import (
	"maps"
	"regexp"
	"slices"
)

var importLine = regexp.MustCompile(`(?m)^\s*import\s+(?:public\s+|weak\s+)?(?:"([^"\n]+)"|'([^'\n]+)')\s*;`)

var comments = regexp.MustCompile(`(?s)/\*.*?\*/|//[^\n]*`)

func ParseImports(content []byte) []string {
	set := make(map[string]bool)
	for _, m := range importLine.FindAllSubmatch(stripComments(content), -1) {
		for _, group := range m[1:] {
			if len(group) > 0 {
				set[string(group)] = true
			}
		}
	}
	return slices.Sorted(maps.Keys(set))
}

var serviceDecl = regexp.MustCompile(`(?m)^\s*service\s+[A-Za-z_][A-Za-z0-9_]*\s*\{`)

func HasService(content []byte) bool {
	return serviceDecl.Match(stripComments(content))
}

func stripComments(content []byte) []byte {
	return comments.ReplaceAllFunc(content, func(m []byte) []byte {
		out := make([]byte, len(m))
		for i, b := range m {
			if b == '\n' {
				out[i] = b
			} else {
				out[i] = ' '
			}
		}
		return out
	})
}
