package twirl

import (
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/scala"
)

var (
	commentRe   = regexp.MustCompile(`(?s)@\*.*?\*@`)
	importRe    = regexp.MustCompile(`(?m)@(import[ \t]+[^\r\n]+)`)
	parameterRe = regexp.MustCompile(`^@(?:this[ \t]*)?\(`)
	dottedRe    = regexp.MustCompile(`[A-Za-z_][\w$]*(?:\.[A-Za-z_][\w$]*)+`)
)

func Parse(content []byte) common.ParsedSource {
	text := commentRe.ReplaceAllString(string(content), "")
	var source strings.Builder
	for _, match := range importRe.FindAllStringSubmatch(text, -1) {
		source.WriteString(match[1] + "\n")
	}
	body := importRe.ReplaceAllString(text, "")
	source.WriteString("class Template {\n")
	for _, parameters := range parameterLists(body) {
		source.WriteString("  def apply" + parameters + ": Unit = ()\n")
	}
	source.WriteString("}\n")
	parsed := scala.Parse([]byte(source.String()))
	found := common.ParsedSource{Imports: parsed.Imports, Origins: parsed.Origins, Conditional: parsed.Conditional}
	for _, name := range dottedRe.FindAllString(body, -1) {
		for end := len(name); end > 0; end = strings.LastIndexByte(name[:end], '.') {
			found.AddQualified(name[:end])
		}
	}
	return found
}

func parameterLists(body string) []string {
	var lists []string
	for {
		body = strings.TrimSpace(body)
		if !parameterRe.MatchString(body) {
			return lists
		}
		start := strings.IndexByte(body, '(')
		end := start
		for end < len(body) && body[end] == '(' {
			closed := closing(body[end:])
			if closed < 0 {
				return lists
			}
			end += closed
		}
		lists = append(lists, body[start:end])
		body = body[end:]
	}
}

func closing(text string) int {
	depth := 0
	quote := byte(0)
	for i := 0; i < len(text); i++ {
		switch c := text[i]; {
		case quote != 0 && c == '\\':
			i++
		case c == quote:
			quote = 0
		case quote != 0:
		case c == '"':
			quote = c
		case c == '(':
			depth++
		case c == ')':
			depth--
			if depth == 0 {
				return i + 1
			}
		}
	}
	return -1
}

func importNames(imports, formats []string) []string {
	var names []string
	for _, written := range imports {
		for _, format := range formats {
			name := strings.TrimSpace(strings.ReplaceAll(written, "%format%", format))
			names = append(names, scala.Parse([]byte("import "+name+"\n")).Imports...)
		}
	}
	slices.Sort(names)
	return slices.Compact(names)
}
