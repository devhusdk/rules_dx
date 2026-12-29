package common

import (
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

var (
	quotedText     = regexp.MustCompile(`"([^"$*]+)"`)
	classReference = regexp.MustCompile(`([A-Za-z_][A-Za-z0-9_.]*)\s*(?:\.class\b|::class\b)`)
	argumentName   = regexp.MustCompile(`^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=`)
)

var scanArguments = map[string][]string{
	"SpringBootApplication": {"scanBasePackages", "scanBasePackageClasses"},
	"ComponentScan":         {"", "value", "basePackages", "basePackageClasses"},
}

func SpringScans(tree *treesitter.Tree, pkg string, imports []string) []string {
	if tree.Root == nil {
		return nil
	}
	var out []string
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if tree.Type(n) != "annotation" {
			return true
		}
		text := tree.Text(n)
		keys := scanArguments[typeName(strings.TrimPrefix(text, "@"))]
		_, arguments, found := strings.Cut(text, "(")
		if !found || keys == nil {
			return false
		}
		for _, argument := range topLevelArguments(strings.TrimSuffix(arguments, ")")) {
			key := ""
			if named := argumentName.FindStringSubmatch(argument); named != nil {
				key = named[1]
			}
			if slices.Contains(keys, key) {
				out = UnionStrings(out, scannedIn(argument, pkg, imports))
			}
		}
		return false
	})
	return out
}

func scannedIn(argument, pkg string, imports []string) []string {
	var out []string
	for _, match := range quotedText.FindAllStringSubmatch(argument, -1) {
		out = append(out, match[1])
	}
	for _, match := range classReference.FindAllStringSubmatch(argument, -1) {
		name := match[1]
		if i := slices.IndexFunc(imports, func(imp string) bool { return strings.HasSuffix(imp, "."+name) }); i >= 0 {
			name = imports[i]
		}
		if i := strings.LastIndexByte(name, '.'); i >= 0 {
			out = append(out, name[:i])
		} else if pkg != "" {
			out = append(out, pkg)
		}
	}
	return out
}

func topLevelArguments(text string) []string {
	var out []string
	depth, start, quoted := 0, 0, false
	for i, r := range text {
		switch {
		case r == '"':
			quoted = !quoted
		case quoted:
		case r == '(' || r == '[' || r == '{':
			depth++
		case r == ')' || r == ']' || r == '}':
			depth--
		case r == ',' && depth == 0:
			out = append(out, text[start:i])
			start = i + 1
		}
	}
	return append(out, text[start:])
}
