package swift

import (
	"regexp"
	"sort"
	"strings"
)

var (
	importLine = regexp.MustCompile(`(?m)^[ \t]*(?:@\w+(?:\([^)]*\))?[ \t]+|(?:public|internal|package|private|fileprivate)[ \t]+)*import[ \t]+(?:(?:typealias|struct|class|enum|protocol|let|var|func)[ \t]+)?([A-Za-z_][A-Za-z0-9_]*)`)
	mainAttr   = regexp.MustCompile(`(?m)^[ \t]*(?:@\w+(?:\([^)]*\))?[ \t]+)*@main\b`)
)

func codeOnly(content []byte) string {
	s := string(content)
	var out strings.Builder
	out.Grow(len(s))
	blank := func(from, to int) {
		out.WriteByte(' ')
		out.WriteString(strings.Repeat("\n", strings.Count(s[from:to], "\n")))
	}
	for i := 0; i < len(s); {
		switch {
		case strings.HasPrefix(s[i:], "//"):
			end := strings.IndexByte(s[i:], '\n')
			if end < 0 {
				end = len(s) - i
			}
			i += end
		case strings.HasPrefix(s[i:], "/*"):
			end := skipBlockComment(s, i)
			blank(i, end)
			i = end
		case s[i] == '"' || s[i] == '#' && rawStringStart(s, i):
			end := skipString(s, i)
			blank(i, end)
			i = end
		default:
			out.WriteByte(s[i])
			i++
		}
	}
	return out.String()
}

func skipBlockComment(s string, i int) int {
	depth := 0
	for i < len(s) {
		switch {
		case strings.HasPrefix(s[i:], "/*"):
			depth++
			i += 2
		case strings.HasPrefix(s[i:], "*/"):
			depth--
			i += 2
			if depth == 0 {
				return i
			}
		default:
			i++
		}
	}
	return len(s)
}

func rawStringStart(s string, i int) bool {
	j := i
	for j < len(s) && s[j] == '#' {
		j++
	}
	return j < len(s) && s[j] == '"'
}

func skipString(s string, i int) int {
	hashes := 0
	for s[i] == '#' {
		hashes++
		i++
	}
	quote := `"`
	if strings.HasPrefix(s[i:], `"""`) {
		quote = `"""`
	}
	i += len(quote)
	closer := quote + strings.Repeat("#", hashes)
	escape := `\` + strings.Repeat("#", hashes)
	for i < len(s) {
		switch {
		case strings.HasPrefix(s[i:], closer):
			return i + len(closer)
		case strings.HasPrefix(s[i:], escape+"("):
			i = skipInterpolation(s, i+len(escape)+1)
		case strings.HasPrefix(s[i:], escape):
			i += len(escape) + 1
		case s[i] == '\n' && quote == `"`:
			return i
		default:
			i++
		}
	}
	return len(s)
}

func skipInterpolation(s string, i int) int {
	depth := 1
	for i < len(s) {
		switch {
		case s[i] == '"' || s[i] == '#' && rawStringStart(s, i):
			i = skipString(s, i)
		case s[i] == '(':
			depth++
			i++
		case s[i] == ')':
			depth--
			i++
			if depth == 0 {
				return i
			}
		default:
			i++
		}
	}
	return len(s)
}

func ParseImports(content []byte) []string {
	set := make(map[string]struct{})
	for _, m := range importLine.FindAllStringSubmatch(codeOnly(content), -1) {
		set[m[1]] = struct{}{}
	}
	out := make([]string, 0, len(set))
	for name := range set {
		out = append(out, name)
	}
	sort.Strings(out)
	return out
}

func DefinesMain(content []byte) bool { return mainAttr.MatchString(codeOnly(content)) }

func IsEntryFile(name string) bool { return strings.EqualFold(name, "main.swift") }
