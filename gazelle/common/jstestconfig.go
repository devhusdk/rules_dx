package common

import (
	"path"
	"slices"
	"strings"
)

var jsTestConfigKeys = map[string]bool{
	"setupFiles":          true,
	"setupFilesAfterEnv":  true,
	"globalSetup":         true,
	"globalTeardown":      true,
	"snapshotSerializers": true,
}

var jsTestRootKeys = map[string]bool{"root": true, "rootDir": true}

func IsJSTestConfig(name string) bool {
	base := path.Base(name)
	stem := strings.TrimSuffix(base, path.Ext(base))
	if !strings.HasSuffix(stem, ".config") || !HasExt(base, JSModuleExts) {
		return false
	}
	switch strings.TrimSuffix(stem, ".config") {
	case "jest", "vitest", "vite":
		return true
	}
	return false
}

func ScanJSTestConfig(src []byte, isFile func(spec string) bool, add func(string)) {
	specs, roots := jsTestConfigPaths(src)
	isModule := func(spec string) bool {
		return isFile(spec) || slices.ContainsFunc(JSModuleExts, func(ext string) bool { return isFile(spec + ext) })
	}
	for _, spec := range specs {
		file, inRoot := strings.CutPrefix(spec, "<rootDir>/")
		exists := isFile
		if inRoot || isRelativeSpec(spec) {
			exists = isModule
		}
		found := false
		for _, root := range roots {
			if moved := path.Join(root, file); exists(moved) {
				add("./" + moved)
				found = true
			}
		}
		switch {
		case found || spec == "" || strings.Contains(file, "<"):
		case inRoot || !isRelativeSpec(spec) && isFile(spec):
			add("./" + file)
		default:
			add(spec)
		}
	}
}

func jsTestConfigPaths(src []byte) (specs, roots []string) {
	n := len(src)
	addSpec := func(spec string) { specs = append(specs, spec) }
	i := 0
	for i < n {
		c := src[i]
		if np, ok := skipComment(src, i); ok {
			i = np
			continue
		}
		var key string
		next := i + 1
		switch {
		case c == '\'' || c == '"':
			s, np, ok := parseQuoted(src, i)
			if !ok {
				i = np
				continue
			}
			key, next = s, np
		case c == '`':
			i = skipTemplate(src, i)
			continue
		case c == '/' && isRegexStart(src, i):
			i = skipRegex(src, i)
			continue
		case isIdentStart(c):
			j := i + 1
			for j < n && isIdentChar(src[j]) {
				j++
			}
			if isPrecededByDot(src, i) {
				i = j
				continue
			}
			key, next = string(src[i:j]), j
		}
		i = next
		if !jsTestConfigKeys[key] && !jsTestRootKeys[key] {
			continue
		}
		p := skipTrivia(src, next)
		if p >= n || src[p] != ':' {
			continue
		}
		p = skipTrivia(src, p+1)
		if p >= n {
			return specs, roots
		}
		if jsTestRootKeys[key] {
			var parts []string
			parts, i = scanValueStrings(src, p)
			if root := path.Join(parts...); root != "" && root != "." && !slices.Contains(roots, root) {
				roots = append(roots, root)
			}
			continue
		}
		switch src[p] {
		case '\'', '"':
			if s, np, ok := parseQuoted(src, p); ok {
				addSpec(s)
				i = np
			}
		case '[':
			i = scanStringArray(src, p+1, addSpec)
		}
	}
	return specs, roots
}

func scanValueStrings(src []byte, p int) (parts []string, next int) {
	depth := 0
	for p = skipTrivia(src, p); p < len(src); p = skipTrivia(src, p) {
		switch src[p] {
		case '\'', '"':
			part, np, ok := parseQuoted(src, p)
			if ok {
				parts = append(parts, part)
			}
			p = np
			continue
		case '`':
			p = skipTemplate(src, p)
			continue
		case '(', '[', '{':
			depth++
		case ')', ']', '}', ',':
			if depth == 0 {
				return parts, p
			}
			if src[p] != ',' {
				depth--
			}
		}
		p++
	}
	return parts, p
}

func scanStringArray(src []byte, p int, add func(string)) int {
	n := len(src)
	depth := 0
	sep := true
	for p < n {
		p = skipTrivia(src, p)
		if p >= n {
			return p
		}
		c := src[p]
		if c == ',' && depth == 0 {
			sep = true
			p++
			continue
		}
		wasSep := sep
		sep = false
		switch c {
		case '\'', '"':
			s, np, ok := parseQuoted(src, p)
			if !ok {
				return np
			}
			if depth == 0 && wasSep {
				q := skipTrivia(src, np)
				if q < n && (src[q] == ',' || src[q] == ']') {
					add(s)
				}
			}
			p = np
		case '`':
			p = skipTemplate(src, p)
		case '[', '(', '{':
			depth++
			p++
		case ')', '}':
			depth--
			p++
		case ']':
			if depth == 0 {
				return p + 1
			}
			depth--
			p++
		default:
			p++
		}
	}
	return p
}
