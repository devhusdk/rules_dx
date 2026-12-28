package php

import (
	"path"
	"slices"
	"strings"
	"unicode"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedExts = []string{".php"}

const (
	LibraryKind = "php_library"
	TestKind    = "php_test"
	BinaryKind  = "php_binary"
	srcDir      = "src"
	testSuffix  = "Test.php"

	supportSuffix = "_test_support"
)

var testDirs = []string{"tests", "test"}

var treeDirs = append([]string{srcDir}, testDirs...)

func TestTargetName(src string) (string, error) {
	folder, _, _ := strings.Cut(src, "/")
	if slices.Contains(treeDirs, folder) {
		src = path.Base(src)
	}
	parts := strings.Split(strings.TrimSuffix(src, testSuffix), "/")
	for i, part := range parts {
		parts[i] = snake(part)
	}
	return common.Normalize(strings.Join(parts, "_") + "_test")
}

func isTestSource(name string) bool {
	return strings.HasSuffix(name, testSuffix) && len(name) > len(testSuffix)
}

func snake(s string) string {
	runes := []rune(s)
	var b strings.Builder
	for i, r := range runes {
		if unicode.IsUpper(r) && i > 0 {
			prev := runes[i-1]
			nextLower := i+1 < len(runes) && unicode.IsLower(runes[i+1])
			if unicode.IsLower(prev) || unicode.IsDigit(prev) || (unicode.IsUpper(prev) && nextLower) {
				b.WriteByte('_')
			}
		}
		b.WriteRune(unicode.ToLower(r))
	}
	return b.String()
}
