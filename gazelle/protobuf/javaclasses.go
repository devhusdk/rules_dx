package protobuf

import (
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var declaration = regexp.MustCompile(common.QuotedString +
	`|\b(message|enum|service)\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{` +
	`|[{}]` +
	`|\bedition\s*=\s*(` + common.QuotedString + `)\s*;` +
	`|\boption\s+java_multiple_files\s*=\s*(true|false)\s*;` +
	`|\boption\s+java_outer_classname\s*=\s*(` + common.QuotedString + `)\s*;`)

const oneClassPerFile = "2024"

type JavaNames struct {
	Declared   []string
	Services   []string
	TopLevel   []string
	Messages   []string
	Outer      string
	Multiple   string
	OnePerFile bool
}

func parseJavaNames(text string) JavaNames {
	var names JavaNames
	depth := 0
	for _, m := range declaration.FindAllStringSubmatch(text, -1) {
		switch {
		case m[1] != "":
			names.Declared = append(names.Declared, m[2])
			if m[1] == "service" {
				names.Services = append(names.Services, m[2])
			} else if depth == 0 {
				names.TopLevel = append(names.TopLevel, m[2])
				if m[1] == "message" {
					names.Messages = append(names.Messages, m[2])
					names.TopLevel = append(names.TopLevel, m[2]+"OrBuilder")
				}
			}
			depth++
		case m[0] == "{":
			depth++
		case m[0] == "}":
			depth--
		case m[3] != "":
			names.OnePerFile = unquote(m[3]) >= oneClassPerFile
		case m[4] != "":
			names.Multiple = m[4]
		case m[5] != "":
			names.Outer = unquote(m[5])
		}
	}
	return names
}

func (n JavaNames) classes(src string) []string {
	outer := n.Outer
	if outer == "" {
		outer = outerClass(strings.TrimSuffix(path.Base(src), ".proto"))
		switch {
		case n.OnePerFile:
			outer += "Proto"
		case slices.Contains(n.Declared, outer):
			outer += "OuterClass"
		}
	}
	if n.Multiple == "true" || n.OnePerFile && n.Multiple == "" {
		return append([]string{outer}, n.TopLevel...)
	}
	return []string{outer}
}

func (n JavaNames) grpcClasses() []string {
	classes := make([]string, 0, len(n.Services))
	for _, service := range n.Services {
		classes = append(classes, service+"Grpc")
	}
	return classes
}

func outerClass(stem string) string {
	var out strings.Builder
	upper := true
	for _, ch := range stem {
		switch {
		case ch >= 'a' && ch <= 'z' && upper:
			out.WriteRune(ch - 'a' + 'A')
			upper = false
		case ch >= 'a' && ch <= 'z', ch >= 'A' && ch <= 'Z':
			out.WriteRune(ch)
			upper = false
		case ch >= '0' && ch <= '9':
			out.WriteRune(ch)
			upper = true
		default:
			upper = true
		}
	}
	return out.String()
}
