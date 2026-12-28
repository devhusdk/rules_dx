package rego

import (
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedExts = []string{".rego"}

const LibraryKind = "rego_library"

const TestKind = "rego_test"

const (
	testPrefix   = "test_"
	inlineSuffix = "_inline_test"
)

func IsTestSource(name string) bool { return strings.HasSuffix(name, "_test.rego") }

func namedAsTest(name string) bool {
	words := strings.FieldsFunc(strings.ToLower(name), func(r rune) bool { return r == '_' || r == '-' || r == '.' })
	return slices.Contains(words, "test") || slices.Contains(words, "tests")
}

func testName(src string) (string, error) {
	name, err := common.SnakeName(src, SupportedExts)
	if err != nil || namedAsTest(src) {
		return name, err
	}
	return name + inlineSuffix, nil
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func DirTargetName(dir string) (string, error) { return common.DirTargetName(dir) }

func Candidates(name string) []string {
	var out []string
	for i := strings.LastIndexByte(name, '.'); i > 0; i = strings.LastIndexByte(name[:i], '.') {
		out = append(out, name[:i])
	}
	return out
}
