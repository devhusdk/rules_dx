package haskell

import (
	"regexp"
	"sort"
	"strings"
	"unicode/utf8"
)

var (
	importRe = regexp.MustCompile(`^import\s+(?:safe\s+)?(?:qualified\s+)?(?:"[^"]*"\s+)?(?:qualified\s+)?([A-Z][A-Za-z0-9_']*(?:\.[A-Z][A-Za-z0-9_']*)*)`)
	moduleRe = regexp.MustCompile(`^[ \t]*module\s+([A-Z][A-Za-z0-9_']*(?:\.[A-Z][A-Za-z0-9_']*)*)`)
	mainSig  = regexp.MustCompile(`^main\s*(?:::|=)`)
)

type source struct {
	module string
	decls  []string
}

func parse(content []byte) source {
	lines := codeLines(content)
	var src source
	line, col := 0, 0
	for i, l := range lines {
		if m := moduleRe.FindStringSubmatchIndex(l); m != nil {
			src.module = l[m[2]:m[3]]
			line, col = afterWhere(lines, i, m[1])
			break
		}
	}
	line, col = firstToken(lines, line, col)
	if line >= len(lines) {
		return src
	}
	src.decls = append(src.decls, lines[line][col:])
	for _, l := range lines[line+1:] {
		rest := strings.TrimLeft(l, " \t")
		if rest != "" && len(l)-len(rest) == col {
			src.decls = append(src.decls, rest)
		}
	}
	return src
}

func afterWhere(lines []string, line, col int) (int, int) {
	depth := 0
	for ; line < len(lines); line, col = line+1, 0 {
		l := lines[line]
		for ; col < len(l); col++ {
			switch {
			case l[col] == '(':
				depth++
			case l[col] == ')':
				depth--
			case depth == 0 && strings.HasPrefix(l[col:], "where") && !identByte(l, col-1) && !identByte(l, col+len("where")):
				return line, col + len("where")
			}
		}
	}
	return len(lines), 0
}

func firstToken(lines []string, line, col int) (int, int) {
	for ; line < len(lines); line, col = line+1, 0 {
		l := lines[line]
		if col == 0 && strings.HasPrefix(strings.TrimLeft(l, " \t"), "#") {
			continue
		}
		for ; col < len(l); col++ {
			if c := l[col]; c != ' ' && c != '\t' && c != '{' {
				return line, col
			}
		}
	}
	return len(lines), 0
}

func identByte(s string, i int) bool {
	if i < 0 || i >= len(s) {
		return false
	}
	c := s[i]
	return c == '_' || c == '\'' || c >= '0' && c <= '9' || c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z'
}

func codeLines(content []byte) []string {
	s := strings.ReplaceAll(string(content), "\r", "")
	var out strings.Builder
	blank := func(from, to int) {
		for _, c := range []byte(s[from:to]) {
			if c == '\n' {
				out.WriteByte('\n')
			} else {
				out.WriteByte(' ')
			}
		}
	}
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
		case s[i] == '"':
			end := stringEnd(s, i)
			out.WriteByte('"')
			blank(i+1, end)
			if end < len(s) && s[end] == '"' {
				out.WriteByte('"')
			}
			i = end
			if end < len(s) && s[end] == '\n' {
				i--
			}
		case s[i] == '\'' && !identByte(s, i-1) && charEnd(s, i) > 0:
			end := charEnd(s, i)
			blank(i, end+1)
			i = end
		default:
			out.WriteByte(s[i])
		}
	}
	return strings.Split(out.String(), "\n")
}

func stringEnd(s string, open int) int {
	for j := open + 1; j < len(s); j++ {
		switch s[j] {
		case '"', '\n':
			return j
		case '\\':
			if j+1 < len(s) && strings.ContainsRune(" \t\n", rune(s[j+1])) {
				gap := strings.IndexByte(s[j+1:], '\\')
				if gap < 0 {
					return len(s)
				}
				j += 1 + gap
			} else {
				j++
			}
		}
	}
	return len(s)
}

func charEnd(s string, open int) int {
	rest := s[open+1:]
	if strings.HasPrefix(rest, "\\") {
		if len(rest) < 3 {
			return 0
		}
		if end := strings.IndexAny(rest[2:], "'\n"); end >= 0 && rest[2+end] == '\'' {
			return open + 3 + end
		}
		return 0
	}
	r, size := utf8.DecodeRuneInString(rest)
	if r == '\'' || r == '\n' || r == utf8.RuneError || size >= len(rest) || rest[size] != '\'' {
		return 0
	}
	return open + 1 + size
}

func ParseImports(content []byte) []string {
	set := make(map[string]struct{})
	for _, decl := range parse(content).decls {
		if m := importRe.FindStringSubmatch(decl); m != nil {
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
	src := parse(content)
	if src.module == "Main" {
		return true
	}
	for _, decl := range src.decls {
		if mainSig.MatchString(decl) {
			return true
		}
	}
	return false
}

func ParseModule(content []byte) string { return parse(content).module }
