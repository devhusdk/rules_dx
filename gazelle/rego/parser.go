package rego

import (
	"regexp"
	"sort"
	"strings"
)

const (
	identifier = `[A-Za-z_][A-Za-z0-9_]*`
	reference  = `(` + identifier + `(?:\.` + identifier + `|\["[^"\\\n]+"\])*)`
)

var (
	packageRe = regexp.MustCompile(`(?m)^[ \t]*package[ \t]+` + reference)
	importRe  = regexp.MustCompile(`(?m)^[ \t]*import[ \t]+` + reference + `(?:[ \t]+as[ \t]+` + identifier + `)?[ \t\r]*$`)
	keyRe     = regexp.MustCompile(`\["([^"]+)"\]`)
	opaqueRe  = regexp.MustCompile("`[^`]*`|\"(?:[^\"\\\\\\n]|\\\\.)*\"|#[^\\n]*")
)

func stripOpaque(content []byte) []byte {
	return opaqueRe.ReplaceAllFunc(content, func(m []byte) []byte {
		if m[0] == '"' {
			return m
		}
		return nil
	})
}

func dotted(ref []byte) string { return string(keyRe.ReplaceAll(ref, []byte(".$1"))) }

func ParsePackage(content []byte) string {
	if m := packageRe.FindSubmatch(stripOpaque(content)); m != nil {
		return dotted(m[1])
	}
	return ""
}

func ParseImports(content []byte) []string {
	seen := map[string]bool{}
	var out []string
	for _, m := range importRe.FindAllSubmatch(stripOpaque(content), -1) {
		ref, ok := strings.CutPrefix(dotted(m[1]), "data.")
		if !ok || ref == "" || seen[ref] {
			continue
		}
		seen[ref] = true
		out = append(out, ref)
	}
	sort.Strings(out)
	return out
}
