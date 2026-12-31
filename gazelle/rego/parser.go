package rego

import (
	"bytes"
	"regexp"
	"slices"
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
	ruleRe    = regexp.MustCompile(`^[ \t]*(default[ \t]+)?` + reference + `(\()?`)
	stringRe  = regexp.MustCompile(`"(?:[^"\\\n]|\\.)*"`)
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

type ruleKinds struct {
	tests, others, v0 bool
}

func opensBody(code []byte) bool {
	depth := 0
	for i, c := range code {
		switch c {
		case '(', '[':
			depth++
		case ')', ']':
			depth--
		case '{':
			if depth > 0 {
				continue
			}
			head := bytes.TrimSpace(code[:i])
			words := strings.Fields(string(head))
			return len(words) > 0 && !slices.Contains(words, "if") && words[len(words)-1] != "contains" &&
				!bytes.ContainsAny(head[len(head)-1:], "=|&+-*/<>,")
		}
	}
	return false
}

func parseRules(content []byte) ruleKinds {
	var found ruleKinds
	depth, continued := 0, false
	for line := range bytes.Lines(stripOpaque(content)) {
		code := stringRe.ReplaceAll(line, []byte(`""`))
		if m := ruleRe.FindSubmatch(line); m != nil && depth == 0 && !continued {
			found.v0 = found.v0 || opensBody(code)
			name := dotted(m[2])
			switch {
			case slices.Contains([]string{"package", "import", "else"}, name):
			case len(m[3]) == 0 && slices.ContainsFunc(strings.Split(name, "."), func(term string) bool { return strings.HasPrefix(term, testPrefix) }):
				found.tests = true
			default:
				found.others = true
			}
		}
		for _, c := range code {
			switch c {
			case '{', '[', '(':
				depth++
			case '}', ']', ')':
				depth--
			}
		}
		if words := bytes.Fields(code); len(words) > 0 {
			continued = slices.Contains([]string{"if", "=", ":="}, string(words[len(words)-1]))
		}
	}
	return found
}
