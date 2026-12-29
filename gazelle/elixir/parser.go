package elixir

import (
	"cmp"
	"maps"
	"slices"
	"strings"
	"unicode/utf8"

	"github.com/devhusdk/rules_dx/gazelle/common/broken"
)

const moduleKeyword = "__MODULE__"

type tokKind int

const (
	tkNone tokKind = iota
	tkAlias
	tkIdent
	tkKey
	tkAtom
	tkString
	tkNumber
	tkPunct
)

type token struct {
	kind     tokKind
	val      string
	interp   bool
	afterDot bool
	charlist bool
}

func (t token) is(kind tokKind, val string) bool { return t.kind == kind && t.val == val }

type lexer struct {
	s      string
	i      int
	toks   []token
	open   []byte
	broken bool
}

func lex(s string) []token {
	l := &lexer{s: s}
	l.code(false)
	return l.toks
}

func unclosed(content string) bool {
	l := &lexer{s: content}
	l.code(false)
	return l.broken || len(l.open) > 0
}

func (l *lexer) bracket(c byte) {
	if at := strings.IndexByte(")]}", c); at >= 0 {
		if len(l.open) == 0 || l.open[len(l.open)-1] != "([{"[at] {
			l.broken = true
			return
		}
		l.open = l.open[:len(l.open)-1]
	} else if strings.IndexByte("([{", c) >= 0 {
		l.open = append(l.open, c)
	}
}

func (l *lexer) peek(k int) byte {
	if l.i+k < len(l.s) {
		return l.s[l.i+k]
	}
	return 0
}

func isUpper(c byte) bool { return c >= 'A' && c <= 'Z' }
func isLower(c byte) bool { return c >= 'a' && c <= 'z' }
func isDigit(c byte) bool { return c >= '0' && c <= '9' }
func isIdentStart(c byte) bool {
	return isLower(c) || c == '_' || c >= 0x80
}

func isIdentChar(c byte) bool {
	return isUpper(c) || isLower(c) || isDigit(c) || c == '_' || c >= 0x80
}

func (l *lexer) emit(t token) { l.toks = append(l.toks, t) }

func (l *lexer) code(nested bool) {
	depth := 0
	for l.i < len(l.s) {
		c := l.s[l.i]
		switch {
		case c == '#':
			for l.i < len(l.s) && l.s[l.i] != '\n' {
				l.i++
			}
		case c == ' ' || c == '\t' || c == '\n' || c == '\r':
			l.i++
		case c == '"' || c == '\'':
			idx := l.str(c, true)
			l.toks[idx].charlist = c == '\''
		case c == '~' && (isLower(l.peek(1)) || isUpper(l.peek(1))) && l.sigil():
		case c == '?':
			l.i++
			if l.peek(0) == '\\' {
				l.i++
			}
			if l.i < len(l.s) {
				_, size := utf8.DecodeRuneInString(l.s[l.i:])
				l.i += size
			}
		case c == ':':
			l.atom()
		case isUpper(c):
			l.alias()
		case isIdentStart(c):
			l.ident()
		case isDigit(c):
			start := l.i
			l.i++
			for l.i < len(l.s) && (isIdentChar(l.s[l.i]) || (l.s[l.i] == '.' && isDigit(l.peek(1)))) {
				l.i++
			}
			l.emit(token{kind: tkNumber, val: l.s[start:l.i]})
		case c == '{':
			depth++
			l.bracket(c)
			l.i++
			l.emit(token{kind: tkPunct, val: "{"})
		case c == '}':
			l.i++
			if nested && depth == 0 {
				return
			}
			depth--
			l.bracket(c)
			l.emit(token{kind: tkPunct, val: "}"})
		default:
			l.i++
			l.bracket(c)
			l.emit(token{kind: tkPunct, val: string(c)})
		}
	}
}

func (l *lexer) afterDot(start int) bool {
	return start > 0 && l.s[start-1] == '.' && (start < 2 || l.s[start-2] != '.')
}

func (l *lexer) isKeySuffix() bool {
	return l.peek(0) == ':' && l.peek(1) != ':'
}

func (l *lexer) word() string {
	start := l.i
	for l.i < len(l.s) && isIdentChar(l.s[l.i]) {
		l.i++
	}
	if l.i < len(l.s) && (l.s[l.i] == '?' || l.s[l.i] == '!') {
		l.i++
	}
	return l.s[start:l.i]
}

func (l *lexer) dotted(head string) string {
	for l.peek(0) == '.' && isUpper(l.peek(1)) {
		l.i++
		start := l.i
		for l.i < len(l.s) && isIdentChar(l.s[l.i]) {
			l.i++
		}
		head += "." + l.s[start:l.i]
	}
	return head
}

func (l *lexer) alias() {
	start := l.i
	for l.i < len(l.s) && isIdentChar(l.s[l.i]) {
		l.i++
	}
	name := l.dotted(l.s[start:l.i])
	if l.isKeySuffix() && !strings.Contains(name, ".") {
		l.i++
		l.emit(token{kind: tkKey, val: name})
		return
	}
	l.emit(token{kind: tkAlias, val: name, afterDot: l.afterDot(start)})
}

func (l *lexer) ident() {
	start := l.i
	name := l.word()
	if name == moduleKeyword {
		l.emit(token{kind: tkAlias, val: l.dotted(name), afterDot: l.afterDot(start)})
		return
	}
	if l.isKeySuffix() {
		l.i++
		l.emit(token{kind: tkKey, val: name})
		return
	}
	l.emit(token{kind: tkIdent, val: name, afterDot: l.afterDot(start)})
}

func (l *lexer) atom() {
	switch next := l.peek(1); {
	case next == ':':
		l.i += 2
		l.emit(token{kind: tkPunct, val: "::"})
	case next == '"' || next == '\'':
		l.i++
		idx := l.str(next, true)
		l.toks[idx].kind = tkAtom
	case isIdentStart(next) || isUpper(next):
		l.i++
		l.emit(token{kind: tkAtom, val: l.word()})
	default:
		l.i++
		l.emit(token{kind: tkPunct, val: ":"})
	}
}

func (l *lexer) str(q byte, interp bool) int {
	closing := string(q)
	if l.peek(1) == q && l.peek(2) == q {
		closing = strings.Repeat(string(q), 3)
	}
	l.i += len(closing)
	return l.body(closing, interp)
}

func (l *lexer) body(closing string, interp bool) int {
	idx := len(l.toks)
	l.emit(token{kind: tkString})
	var b strings.Builder
	hadInterp, closed := false, false
	for l.i < len(l.s) {
		if strings.HasPrefix(l.s[l.i:], closing) {
			l.i += len(closing)
			closed = true
			break
		}
		c := l.s[l.i]
		switch {
		case c == '\\' && l.i+1 < len(l.s):
			b.WriteString(l.s[l.i : l.i+2])
			l.i += 2
		case interp && c == '#' && l.peek(1) == '{':
			hadInterp = true
			l.i += 2
			l.code(true)
		default:
			b.WriteByte(c)
			l.i++
		}
	}
	l.broken = l.broken || !closed
	l.toks[idx].val = b.String()
	l.toks[idx].interp = hadInterp
	return idx
}

var sigilClose = map[byte]byte{'(': ')', '[': ']', '{': '}', '<': '>', '/': '/', '|': '|', '"': '"', '\'': '\''}

func (l *lexer) sigil() bool {
	j := l.i + 1
	lower := isLower(l.s[j])
	if lower {
		j++
	} else {
		for j < len(l.s) && (isUpper(l.s[j]) || isDigit(l.s[j])) {
			j++
		}
	}
	if j >= len(l.s) {
		return false
	}
	d := l.s[j]
	closeCh, ok := sigilClose[d]
	if !ok {
		return false
	}
	l.i = j
	if (d == '"' || d == '\'') && l.peek(1) == d && l.peek(2) == d {
		l.str(d, lower)
	} else {
		l.i++
		l.body(string(closeCh), lower)
	}
	for l.i < len(l.s) && (isLower(l.s[l.i]) || isUpper(l.s[l.i]) || isDigit(l.s[l.i])) {
		l.i++
	}
	return true
}

type fileInfo struct {
	defs    []string
	refs    map[string]bool
	strings []string
}

var protocolTypes = map[string]bool{
	"Any": true, "Atom": true, "BitString": true, "Float": true, "Function": true, "Integer": true,
	"List": true, "Map": true, "PID": true, "Port": true, "Reference": true, "Tuple": true,
}

type frame struct {
	module string
	depth  int
}

func analyze(content []byte) fileInfo {
	if unclosed(string(content)) {
		broken.Note(content)
	}
	toks := lex(string(content))
	var stack []frame
	depth := 0
	scopes := []map[string]string{{}}
	alias := func(short, full string) { scopes[len(scopes)-1][short] = full }
	enter := func() {
		depth++
		scopes = append(scopes, map[string]string{})
	}
	defs := make(map[string]bool)
	refs := make(map[string]bool)
	cur := func() string {
		if len(stack) == 0 {
			return ""
		}
		return stack[len(stack)-1].module
	}
	expand := func(name string) string {
		switch {
		case name == moduleKeyword:
			return cur()
		case strings.HasPrefix(name, moduleKeyword+"."):
			if cur() == "" {
				return ""
			}
			return cur() + strings.TrimPrefix(name, moduleKeyword)
		case strings.HasPrefix(name, "Elixir."):
			return strings.TrimPrefix(name, "Elixir.")
		}
		head, rest, _ := strings.Cut(name, ".")
		for _, scope := range slices.Backward(scopes) {
			if target, ok := scope[head]; ok {
				if rest == "" {
					return target
				}
				return target + "." + rest
			}
		}
		return name
	}
	at := func(i int) token {
		if i < len(toks) {
			return toks[i]
		}
		return token{}
	}
	refer := func(name string, called bool) { refs[name] = refs[name] || called }
	called := make(map[int]bool)
	builtin := make(map[int]bool)
	operand := func(start int) []int {
		var indices []int
		nesting := 0
		for end := start; end < len(toks); end++ {
			indices = append(indices, end)
			if toks[end].kind == tkPunct {
				switch toks[end].val {
				case "(", "[", "{":
					nesting++
				case ")", "]", "}":
					nesting--
				}
			}
			if nesting <= 0 {
				break
			}
		}
		return indices
	}
	argument := func(i int) int {
		if at(i).is(tkPunct, "(") {
			return i + 1
		}
		return i
	}
	var texts []string
	delegates := false
	for i := 0; i < len(toks); i++ {
		t := toks[i]
		switch t.kind {
		case tkIdent:
			if t.afterDot {
				continue
			}
			switch t.val {
			case "do", "fn":
				delegates = false
				enter()
			case "raise", "reraise":
				called[argument(i+1)] = true
			case "defdelegate":
				delegates = true
			case "behaviour", "derive":
				if i > 0 && toks[i-1].is(tkPunct, "@") {
					if module, ok := erlangModule(at(i + 1)); ok && t.val == "behaviour" {
						refer(module, true)
					}
					for _, j := range operand(i + 1) {
						called[j] = true
					}
				}
			case "defimpl":
				protocol := argument(i + 1)
				called[protocol] = true
				if at(protocol+1).is(tkPunct, ",") && at(protocol+2).is(tkKey, "for") {
					for _, j := range operand(protocol + 3) {
						builtin[j] = protocolTypes[toks[j].val]
					}
				}
			case "end":
				delegates = false
				if len(stack) > 0 && stack[len(stack)-1].depth == depth {
					stack = stack[:len(stack)-1]
				}
				depth--
				if len(scopes) > 1 {
					scopes = scopes[:len(scopes)-1]
				}
			case "defmodule", "defprotocol":
				name := at(i + 1)
				if name.kind != tkAlias || name.val == moduleKeyword {
					continue
				}
				full := name.val
				switch {
				case strings.HasPrefix(full, moduleKeyword+"."), strings.HasPrefix(full, "Elixir."):
					full = expand(full)
				case cur() != "":
					head, _, _ := strings.Cut(full, ".")
					alias(head, cur()+"."+head)
					full = cur() + "." + full
				}
				if full == "" {
					continue
				}
				defs[full] = true
				i++
				if at(i+1).is(tkIdent, "do") {
					enter()
					stack = append(stack, frame{module: full, depth: depth})
					i++
				}
			case "alias", "require", "import", "use":
				if at(i+1).is(tkPunct, "(") {
					i++
				}
				name, ok := erlangModule(at(i + 1))
				if at(i+1).kind == tkAlias {
					name, ok = expand(at(i+1).val), true
				}
				if !ok {
					continue
				}
				i++
				names := []string{name}
				short := ""
				switch {
				case at(i+1).is(tkPunct, ".") && at(i+2).is(tkPunct, "{"):
					base := names[0]
					names = nil
					for i += 2; i+1 < len(toks) && !at(i+1).is(tkPunct, "}"); i++ {
						if at(i+1).kind == tkAlias && base != "" {
							names = append(names, base+"."+at(i+1).val)
						}
					}
					i++
				case (t.val == "alias" || t.val == "require") && at(i+1).is(tkPunct, ",") && at(i+2).is(tkKey, "as") && at(i+3).kind == tkAlias:
					short = at(i + 3).val
					i += 3
				}
				for _, full := range names {
					if full == "" {
						continue
					}
					if t.val != "alias" {
						refer(full, true)
					}
					if t.val == "alias" || short != "" {
						alias(cmp.Or(short, lastSegment(full)), full)
					}
				}
			}
		case tkAlias:
			if t.afterDot || t.val == moduleKeyword || builtin[i] {
				continue
			}
			if name := expand(t.val); name != "" {
				refer(name, called[i] || at(i+1).is(tkPunct, ".") || i > 0 && toks[i-1].is(tkPunct, "%"))
			}
		case tkKey:
			if delegates && t.val == "to" {
				if module, ok := erlangModule(at(i + 1)); ok {
					refer(module, true)
				}
				called[i+1] = true
				delegates = false
			}
		case tkString:
			texts = append(texts, strings.TrimPrefix(t.val, "/"))
		case tkAtom:
			if module, ok := erlangModule(t); ok && at(i+1).is(tkPunct, ".") && at(i+2).kind == tkIdent && at(i+2).afterDot {
				refer(module, true)
			}
		case tkNone, tkNumber, tkPunct:
		}
	}
	return fileInfo{defs: slices.Sorted(maps.Keys(defs)), refs: refs, strings: texts}
}

func erlangModule(t token) (string, bool) {
	name := strings.TrimPrefix(t.val, "Elixir.")
	return name, t.kind == tkAtom && !t.interp && name != ""
}

func lastSegment(name string) string {
	if _, last, ok := strings.CutLast(name, "."); ok {
		return last
	}
	return name
}

func ParseDefinitions(content []byte) []string { return analyze(content).defs }

func ParseReferences(content []byte) []string { return slices.Sorted(maps.Keys(analyze(content).refs)) }
