package julia

import (
	"path"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/devhusdk/rules_dx/gazelle/common/broken"
)

type tokenKind int

const (
	wordToken tokenKind = iota
	textToken
	computedToken
	symbolToken
	newlineToken
)

type token struct {
	kind tokenKind
	text string
}

type scanner struct {
	src    string
	pos    int
	tokens []token
	broken bool
}

type source struct {
	program  bool
	imports  []string
	includes []include
	computed bool
}

type include struct {
	file    string
	literal bool
}

const operatorChars = "=!<>&|+-*/%^~"

func isWordStart(r rune) bool { return r == '_' || r >= utf8.RuneSelf || unicode.IsLetter(r) }

func isWordPart(r rune) bool { return isWordStart(r) || unicode.IsDigit(r) }

func (s *scanner) emit(kind tokenKind, text string) {
	s.tokens = append(s.tokens, token{kind, text})
}

func (s *scanner) rest() string { return s.src[s.pos:] }

func (s *scanner) take(match func(r rune) bool) string {
	start := s.pos
	for s.pos < len(s.src) {
		r, size := utf8.DecodeRuneInString(s.rest())
		if !match(r) {
			break
		}
		s.pos += size
	}
	return s.src[start:s.pos]
}

func (s *scanner) comment() {
	if !strings.HasPrefix(s.rest(), "#=") {
		s.take(func(r rune) bool { return r != '\n' })
		return
	}
	depth := 0
	for s.pos < len(s.src) {
		switch rest := s.rest(); {
		case strings.HasPrefix(rest, "#="):
			depth++
			s.pos += 2
		case strings.HasPrefix(rest, "=#"):
			depth--
			s.pos += 2
		default:
			s.pos++
		}
		if depth == 0 {
			return
		}
	}
	s.broken = true
}

func (s *scanner) quoted(raw bool) {
	mark := s.src[s.pos : s.pos+1]
	if triple := strings.Repeat(mark, 3); strings.HasPrefix(s.rest(), triple) {
		mark = triple
	}
	s.pos += len(mark)
	start, literal := s.pos, !raw && mark == `"`
	for s.pos < len(s.src) {
		switch rest := s.rest(); {
		case strings.HasPrefix(rest, mark):
			kind := computedToken
			if literal {
				kind = textToken
			}
			s.emit(kind, s.src[start:s.pos])
			s.pos += len(mark)
			return
		case rest[0] == '\\':
			literal = false
			s.pos = min(s.pos+2, len(s.src))
		case rest[0] == '$' && !raw:
			literal = false
			s.pos++
			if strings.HasPrefix(s.rest(), "(") {
				inner := scanner{src: s.src, pos: s.pos}
				inner.code(true)
				s.pos = inner.pos
				s.broken = s.broken || inner.broken
			}
		default:
			s.pos++
		}
	}
	s.emit(computedToken, "")
	s.broken = true
}

func (s *scanner) character() {
	s.pos++
	for s.pos < len(s.src) && s.src[s.pos] != '\n' {
		switch s.src[s.pos] {
		case '\\':
			s.pos = min(s.pos+2, len(s.src))
		case '\'':
			s.pos++
			s.emit(computedToken, "")
			return
		default:
			s.pos++
		}
	}
}

func (s *scanner) followsValue() bool {
	before, _ := utf8.DecodeLastRuneInString(s.src[:s.pos])
	return s.pos > 0 && (isWordPart(before) || strings.ContainsRune(`)]}'".!`, before))
}

var openers = map[rune]rune{')': '(', ']': '[', '}': '{'}

func (s *scanner) code(nested bool) {
	var open []rune
	for s.pos < len(s.src) {
		r, size := utf8.DecodeRuneInString(s.rest())
		switch {
		case r == '#':
			s.comment()
		case r == '"' || r == '`':
			before, _ := utf8.DecodeLastRuneInString(s.src[:s.pos])
			s.quoted(r == '"' && s.pos > 0 && isWordPart(before))
		case r == '\'' && !s.followsValue():
			s.character()
		case r == '\n':
			s.pos++
			s.emit(newlineToken, "\n")
		case isWordStart(r):
			start := s.pos
			s.take(isWordPart)
			for strings.HasPrefix(s.rest(), "!") && !strings.HasPrefix(s.rest(), "!=") {
				s.pos++
			}
			s.emit(wordToken, s.src[start:s.pos])
		case unicode.IsDigit(r):
			s.take(isWordPart)
			s.emit(computedToken, "")
		case strings.ContainsRune(operatorChars, r):
			s.emit(symbolToken, s.take(func(r rune) bool { return strings.ContainsRune(operatorChars, r) }))
		case unicode.IsSpace(r):
			s.pos += size
		default:
			s.pos += size
			s.emit(symbolToken, string(r))
			switch r {
			case '(', '[', '{':
				open = append(open, r)
			case ')', ']', '}':
				if len(open) == 0 || open[len(open)-1] != openers[r] {
					s.broken = true
					continue
				}
				open = open[:len(open)-1]
				if nested && len(open) == 0 {
					return
				}
			}
		}
	}
	s.broken = s.broken || len(open) > 0
}

func scan(content []byte) []token {
	s := scanner{src: string(content)}
	s.code(false)
	if s.broken {
		broken.Note(content)
	}
	tokens := make([]token, 0, len(s.tokens))
	for _, t := range s.tokens {
		if t.kind == newlineToken && len(tokens) > 0 && continues(tokens[len(tokens)-1]) {
			continue
		}
		tokens = append(tokens, t)
	}
	return tokens
}

func continues(t token) bool {
	return t.kind == symbolToken && (strings.Contains("(,", t.text) || strings.ContainsAny(t.text, operatorChars))
}

func symbol(t token, text string) bool { return t.kind == symbolToken && t.text == text }

func word(t token, text string) bool { return t.kind == wordToken && t.text == text }

func parseSource(content []byte) source {
	tokens := scan(content)
	var out source
	for i, t := range tokens {
		after := i > 0 && (symbol(tokens[i-1], ".") || symbol(tokens[i-1], ":"))
		switch {
		case word(t, "main") && i > 0 && symbol(tokens[i-1], "@"):
			out.program = true
		case (word(t, "using") || word(t, "import")) && !after:
			for _, name := range importedPackages(tokens[i+1:]) {
				if !slices.Contains(out.imports, name) {
					out.imports = append(out.imports, name)
				}
			}
		case word(t, "include") && i+1 < len(tokens) && symbol(tokens[i+1], "("):
			out.includes = append(out.includes, includedFile(tokens[i+2:]))
		case loadsComputed(tokens, i):
			out.computed = true
		}
	}
	out.program = out.program || slices.ContainsFunc(lines(tokens), checksProgramFile)
	slices.Sort(out.imports)
	return out
}

func loadsComputed(tokens []token, i int) bool {
	t := tokens[i]
	member := func(module string) bool { return i > 1 && symbol(tokens[i-1], ".") && word(tokens[i-2], module) }
	return word(t, "include") || word(t, "include_string") || word(t, "evalfile") || word(t, "require") && member("Base") || word(t, "parse") && member("Meta") ||
		symbol(t, "$") && i > 0 && (word(tokens[i-1], "using") || word(tokens[i-1], "import"))
}

func lines(tokens []token) [][]token {
	var out [][]token
	start := 0
	for i, t := range tokens {
		if t.kind == newlineToken || symbol(t, ";") {
			out = append(out, tokens[start:i])
			start = i + 1
		}
	}
	return append(out, tokens[start:])
}

func checksProgramFile(line []token) bool {
	has := func(match func(i int, t token) bool) bool {
		for i, t := range line {
			if match(i, t) {
				return true
			}
		}
		return false
	}
	return has(func(_ int, t token) bool { return word(t, "PROGRAM_FILE") }) &&
		has(func(i int, t token) bool { return word(t, "__FILE__") && i > 0 && symbol(line[i-1], "@") }) &&
		has(func(_ int, t token) bool { return symbol(t, "==") || symbol(t, "===") || word(t, "samefile") })
}

func importedPackages(tokens []token) []string {
	var out []string
	for i := 0; i < len(tokens); i++ {
		if tokens[i].kind == wordToken && !slices.Contains([]string{"Base", "Core", "Main"}, tokens[i].text) {
			out = append(out, tokens[i].text)
		}
		for i < len(tokens) && !symbol(tokens[i], ",") {
			if tokens[i].kind == newlineToken || symbol(tokens[i], ":") || symbol(tokens[i], ";") || symbol(tokens[i], ")") {
				return out
			}
			i++
		}
	}
	return out
}

func includedFile(tokens []token) include {
	var argument []token
	depth := 0
	for _, t := range tokens {
		switch {
		case t.kind == newlineToken:
			continue
		case symbol(t, "("):
			depth++
		case symbol(t, ")") && depth == 0:
			return includePath(argument)
		case symbol(t, ")"):
			depth--
		case symbol(t, ",") && depth == 0:
			argument = nil
			continue
		}
		argument = append(argument, t)
	}
	return include{}
}

func includePath(tokens []token) include {
	if len(tokens) == 1 && tokens[0].kind == textToken {
		return include{file: tokens[0].text, literal: true}
	}
	if len(tokens) < 3 || !word(tokens[0], "joinpath") || !symbol(tokens[1], "(") || !symbol(tokens[len(tokens)-1], ")") {
		return include{}
	}
	parts := tokens[2 : len(tokens)-1]
	if len(parts) > 2 && symbol(parts[0], "@") && word(parts[1], "__DIR__") && symbol(parts[2], ",") {
		parts = parts[3:]
	}
	var names []string
	for i, t := range parts {
		if i%2 == 1 && !symbol(t, ",") || i%2 == 0 && t.kind != textToken {
			return include{}
		}
		if i%2 == 0 {
			names = append(names, t.text)
		}
	}
	return include{file: path.Join(names...), literal: len(names) > 0}
}
