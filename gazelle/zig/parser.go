package zig

import (
	"maps"
	"slices"
	"strings"
)

type token struct {
	text    string
	literal bool
}

func (t token) is(text string) bool { return !t.literal && t.text == text }

func scan(content []byte) []token {
	s := string(content)
	var out []token
	for i := 0; i < len(s); {
		c := s[i]
		switch {
		case c == '/' && i+1 < len(s) && s[i+1] == '/', c == '\\' && i+1 < len(s) && s[i+1] == '\\':
			for i < len(s) && s[i] != '\n' {
				i++
			}
		case c == '"' || c == '\'':
			j := i + 1
			for j < len(s) && s[j] != c && s[j] != '\n' {
				if s[j] == '\\' {
					j++
				}
				j++
			}
			closed := j < len(s) && s[j] == c
			if j > len(s) {
				j = len(s)
			}
			if c == '"' && closed {
				out = append(out, token{text: s[i+1 : j], literal: true})
			}
			i = j + 1
		case c == '@' || c == '_' || c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z':
			j := i + 1
			for j < len(s) && (s[j] == '_' || s[j] >= 'a' && s[j] <= 'z' || s[j] >= 'A' && s[j] <= 'Z' || s[j] >= '0' && s[j] <= '9') {
				j++
			}
			out = append(out, token{text: s[i:j]})
			i = j
		case c == ' ' || c == '\t' || c == '\r' || c == '\n':
			i++
		default:
			out = append(out, token{text: s[i : i+1]})
			i++
		}
	}
	return out
}

func IsLocalImport(name string) bool {
	return strings.HasSuffix(name, ".zig") || strings.HasSuffix(name, ".zon")
}

type fileFacts struct {
	imports  []string
	fileRefs []string
	texts    []string
	main     bool
	tests    bool
}

func analyze(content []byte) fileFacts {
	toks := scan(content)
	var imports, refs []string
	main := false
	for i := 0; i+3 < len(toks); i++ {
		if toks[i].is("pub") && declaresMain(toks[i+1:]) {
			main = true
		}
		if !toks[i+1].is("(") || !toks[i+2].literal || !toks[i+3].is(")") || toks[i+2].text == "" {
			continue
		}
		arg := toks[i+2].text
		switch {
		case toks[i].is("@import") && IsLocalImport(arg), toks[i].is("@embedFile"):
			refs = append(refs, arg)
		case toks[i].is("@import"):
			imports = append(imports, arg)
		}
	}
	return fileFacts{imports: sortedUnique(imports), fileRefs: sortedUnique(refs), texts: plainTexts(toks), main: main, tests: hasTests(toks)}
}

var mainQualifiers = []string{"export", "inline", "noinline"}

func declaresMain(toks []token) bool {
	for len(toks) > 0 && slices.ContainsFunc(mainQualifiers, toks[0].is) {
		toks = toks[1:]
	}
	return len(toks) > 2 && toks[0].is("fn") && toks[1].is("main") && toks[2].is("(")
}

func plainTexts(toks []token) []string {
	var texts []string
	for i, t := range toks {
		testName := i > 0 && toks[i-1].is("test")
		ref := i > 1 && toks[i-1].is("(") && (toks[i-2].is("@import") || toks[i-2].is("@embedFile"))
		if t.literal && t.text != "" && !testName && !ref {
			texts = append(texts, t.text)
		}
	}
	return sortedUnique(texts)
}

func hasTests(toks []token) bool {
	depth := 0
	for _, t := range toks {
		switch {
		case t.is("{"):
			depth++
		case t.is("}"):
			depth--
		case depth == 0 && t.is("test"):
			return true
		}
	}
	return false
}

func sortedUnique(names []string) []string {
	set := make(map[string]struct{}, len(names))
	for _, name := range names {
		set[name] = struct{}{}
	}
	return slices.Sorted(maps.Keys(set))
}
