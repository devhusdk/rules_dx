package haskell

import (
	"regexp"
	"strings"
)

var (
	fieldRe       = regexp.MustCompile(`^([A-Za-z][A-Za-z0-9-]*)\s*:(.*)$`)
	conditionalRe = regexp.MustCompile(`(?i)^(if|elif|else)\b`)
)

type cabalField struct {
	section     int
	kind        string
	title       string
	name        string
	value       string
	conditional bool
}

func cabalFields(content string) []cabalField {
	var fields []cabalField
	var section cabalField
	field, condition := -1, -1
	for line := range strings.Lines(content) {
		line = strings.TrimRight(line, " \t\r\n")
		rest := strings.TrimLeft(line, " \t")
		if rest == "" || strings.HasPrefix(rest, "--") {
			continue
		}
		depth := len(line) - len(rest)
		if field >= 0 && depth > field {
			fields[len(fields)-1].value += "\n" + rest
			continue
		}
		field = -1
		if depth <= condition {
			condition = -1
		}
		if m := fieldRe.FindStringSubmatch(rest); m != nil {
			next := section
			if depth == 0 {
				next = cabalField{}
			}
			next.name, next.value, next.conditional = strings.ToLower(m[1]), m[2], condition >= 0
			fields = append(fields, next)
			field = depth
			continue
		}
		switch {
		case depth == 0:
			kind, title, _ := strings.Cut(rest, " ")
			section = cabalField{section: section.section + 1, kind: strings.ToLower(kind), title: strings.TrimSpace(title)}
		case condition < 0 && conditionalRe.MatchString(rest):
			condition = depth
		}
	}
	return fields
}
