package haskell

import (
	"regexp"
	"sort"
	"strings"
)

var (
	importRe = regexp.MustCompile(`^import\s+(?:safe\s+)?(?:qualified\s+)?(?:"[^"]*"\s+)?(?:qualified\s+)?([A-Z][A-Za-z0-9_']*(?:\.[A-Z][A-Za-z0-9_']*)*)`)
	moduleRe = regexp.MustCompile(`^module\s+([A-Z][A-Za-z0-9_']*(?:\.[A-Z][A-Za-z0-9_']*)*)`)
	mainSig  = regexp.MustCompile(`^main\s*(?:::|=)`)
)

func codeLines(content []byte) []string {
	s := string(content)
	var out strings.Builder
	depth := 0
	for i := 0; i < len(s); i++ {
		switch {
		case strings.HasPrefix(s[i:], "{-"):
			depth++
			i++
		case depth > 0 && strings.HasPrefix(s[i:], "-}"):
			depth--
			i++
		case depth > 0:
			if s[i] == '\n' {
				out.WriteByte('\n')
			}
		case strings.HasPrefix(s[i:], "--") && (i+2 >= len(s) || !strings.ContainsRune("!#$%&*+./<=>?@\\^|~:", rune(s[i+2]))):
			for i < len(s) && s[i] != '\n' {
				i++
			}
			out.WriteByte('\n')
		default:
			out.WriteByte(s[i])
		}
	}
	return strings.Split(strings.ReplaceAll(out.String(), "\r", ""), "\n")
}

func ParseImports(content []byte) []string {
	set := make(map[string]struct{})
	for _, line := range codeLines(content) {
		if m := importRe.FindStringSubmatch(line); m != nil {
			set[m[1]] = struct{}{}
		}
	}
	out := make([]string, 0, len(set))
	for name := range set {
		out = append(out, name)
	}
	sort.Strings(out)
	return out
}

func DefinesMain(content []byte) bool {
	lines := codeLines(content)
	if moduleOf(lines) == "Main" {
		return true
	}
	for _, line := range lines {
		if mainSig.MatchString(line) {
			return true
		}
	}
	return false
}

func ParseModule(content []byte) string { return moduleOf(codeLines(content)) }

func moduleOf(lines []string) string {
	for _, line := range lines {
		if m := moduleRe.FindStringSubmatch(line); m != nil {
			return m[1]
		}
	}
	return ""
}
