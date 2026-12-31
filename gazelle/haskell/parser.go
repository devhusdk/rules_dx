package haskell

import (
	"maps"
	"regexp"
	"slices"
	"strings"
	"unicode/utf8"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const moduleName = `\p{Lu}[\p{L}\p{N}_']*(?:\.\p{Lu}[\p{L}\p{N}_']*)*`

var (
	importRe = regexp.MustCompile(`^import\s+(?:safe\s+)?(?:qualified\s+)?(?:"[^"]*"\s+)?(?:qualified\s+)?(` + moduleName + `)`)
	moduleRe = regexp.MustCompile(`^[ \t]*module\s+(` + moduleName + `)`)
	mainSig  = regexp.MustCompile(`^main\s*(?:::|=)`)
	quasiRe  = regexp.MustCompile(`^\[(?:` + moduleName + `\.)?[\p{Ll}_][\p{L}\p{N}_']*\|`)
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
	decl := []string{lines[line][col:]}
	for _, l := range lines[line+1:] {
		rest := strings.TrimLeft(l, " \t")
		if rest == "" {
			continue
		}
		if len(l)-len(rest) <= col {
			src.decls = append(src.decls, strings.Join(decl, "\n"))
			decl = decl[:0]
		}
		decl = append(decl, rest)
	}
	src.decls = append(src.decls, strings.Join(decl, "\n"))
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
	s := unliterate(strings.ReplaceAll(string(content), "\r", ""))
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
		case s[i] == '[' && quasiLen(s[i:]) > 0:
			end := i + quasiLen(s[i:])
			blank(i, end)
			i = end - 1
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

func quasiLen(s string) int {
	opening := quasiRe.FindString(s)
	if opening == "" {
		return 0
	}
	end := strings.Index(s[len(opening):], "|]")
	if end < 0 {
		return 0
	}
	return len(opening) + end + len("|]")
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

func Parse(content []byte) common.ParsedSource {
	src := parse(content)
	main := src.module == "Main"
	set := make(map[string]struct{})
	for _, decl := range src.decls {
		for statement := range strings.SplitSeq(decl, ";") {
			if m := importRe.FindStringSubmatch(strings.TrimSpace(statement)); m != nil {
				set[m[1]] = struct{}{}
			}
		}
		if !main && mainSig.MatchString(decl) {
			main = true
		}
	}
	return common.ParsedSource{Main: main, Imports: slices.Sorted(maps.Keys(set)), Facts: src.module, Conditional: conditionalImports(content)}
}

func conditionalImports(content []byte) map[string]bool {
	depth := 0
	inside, outside := make(map[string]bool), make(map[string]bool)
	for _, line := range codeLines(content) {
		line = strings.TrimSpace(line)
		if directive, found := strings.CutPrefix(line, "#"); found {
			switch directive = strings.TrimSpace(directive); {
			case strings.HasPrefix(directive, "if"):
				depth++
			case strings.HasPrefix(directive, "endif"):
				depth--
			}
			continue
		}
		for statement := range strings.SplitSeq(line, ";") {
			if m := importRe.FindStringSubmatch(strings.TrimSpace(statement)); m != nil {
				if depth > 0 {
					inside[m[1]] = true
				} else {
					outside[m[1]] = true
				}
			}
		}
	}
	maps.DeleteFunc(inside, func(name string, _ bool) bool { return outside[name] })
	if len(inside) == 0 {
		return nil
	}
	return inside
}

func ParseModule(content []byte) string { return parse(content).module }
