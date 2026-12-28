package ocaml

import (
	"errors"
	"strings"
)

type sexp struct {
	atom string
	list []sexp
	leaf bool
}

func (s sexp) field(name string) ([]sexp, bool) {
	for _, item := range s.list {
		if item.head() == name {
			return item.list[1:], true
		}
	}
	return nil, false
}

func (s sexp) head() string {
	if s.leaf || len(s.list) == 0 {
		return ""
	}
	return s.list[0].atom
}

func atoms(items []sexp) []string {
	var out []string
	for _, item := range items {
		if item.leaf {
			out = append(out, item.atom)
		}
	}
	return out
}

var errSexp = errors.New("unbalanced parentheses or quotes")

func parseSexps(text string) ([]sexp, error) {
	open := []sexp{{}}
	add := func(s sexp) { open[len(open)-1].list = append(open[len(open)-1].list, s) }
	for text != "" {
		switch text[0] {
		case ' ', '\t', '\r', '\n', '\f':
			text = text[1:]
		case ';':
			_, text, _ = strings.Cut(text, "\n")
		case '(':
			open = append(open, sexp{})
			text = text[1:]
		case ')':
			if len(open) == 1 {
				return nil, errSexp
			}
			closed := open[len(open)-1]
			open = open[:len(open)-1]
			add(closed)
			text = text[1:]
		case '"':
			value, rest, err := quoted(text[1:])
			if err != nil {
				return nil, err
			}
			add(sexp{atom: value, leaf: true})
			text = rest
		default:
			end := strings.IndexAny(text, " \t\r\n\f;()\"")
			if end < 0 {
				end = len(text)
			}
			add(sexp{atom: text[:end], leaf: true})
			text = text[end:]
		}
	}
	if len(open) != 1 {
		return nil, errSexp
	}
	return open[0].list, nil
}

func quoted(text string) (value, rest string, err error) {
	if strings.HasPrefix(text, `\|`) || strings.HasPrefix(text, `\>`) {
		value, rest, _ = strings.Cut(text[2:], "\n")
		return value, rest, nil
	}
	var out strings.Builder
	for i := 0; i < len(text); i++ {
		switch {
		case text[i] == '"':
			return out.String(), text[i+1:], nil
		case text[i] == '\\' && i+1 < len(text):
			i++
			out.WriteByte(text[i])
		default:
			out.WriteByte(text[i])
		}
	}
	return "", "", errSexp
}
