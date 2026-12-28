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

var toolConfigs = []string{
	".php-cs-fixer.dist.php",
	".php-cs-fixer.php",
	".phpstorm.meta.php",
	"ecs.php",
	"monorepo-builder.php",
	"phpstan-baseline.php",
	"rector.dist.php",
	"rector.php",
	"scoper.inc.php",
}

func isToolConfig(name string) bool {
	return slices.Contains(toolConfigs, name) || strings.HasSuffix(name, ".neon.php") && !strings.Contains(name, "/")
}

func TestTargetName(src string) (string, error) {
	choices, err := testNameChoices(src)
	if err != nil {
		return "", err
	}
	return choices[0], nil
}

func testNameChoices(src string) ([]string, error) {
	paths := []string{src}
	if folder, rest, _ := strings.Cut(src, "/"); slices.Contains(treeDirs, folder) {
		paths = []string{path.Base(src), rest, src}
	}
	names := make([]string, len(paths))
	for i, file := range paths {
		parts := strings.Split(strings.TrimSuffix(file, testSuffix), "/")
		for j, part := range parts {
			parts[j] = snake(part)
		}
		name, err := common.Normalize(strings.Join(parts, "_") + "_test")
		if err != nil {
			return nil, err
		}
		names[i] = name
	}
	return names, nil
}

func testTargetNames(tests []string, holding func(src string) []string) (map[string]string, error) {
	names := make(map[string]string, len(tests))
	choices := make(map[string][]string, len(tests))
	taken := make(map[string]bool)
	var pending []string
	depth := 0
	for _, src := range tests {
		found, err := testNameChoices(src)
		if err != nil {
			return nil, err
		}
		choices[src] = found
		depth = max(depth, len(found))
		if held := holding(src); len(held) == 1 && slices.Contains(found, held[0]) {
			names[src], taken[held[0]] = held[0], true
		} else {
			pending = append(pending, src)
		}
	}
	choice := func(src string, level int) string { return choices[src][min(level, len(choices[src])-1)] }
	for level := range depth {
		wanted := make(map[string]int)
		for _, src := range pending {
			wanted[choice(src, level)]++
		}
		var clashing []string
		for _, src := range pending {
			if name := choice(src, level); wanted[name] == 1 && !taken[name] {
				names[src], taken[name] = name, true
			} else {
				clashing = append(clashing, src)
			}
		}
		pending = clashing
	}
	for _, src := range pending {
		names[src] = choice(src, depth)
	}
	return names, nil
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
