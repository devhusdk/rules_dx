package ocaml

import (
	"bytes"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common/broken"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	lexKind   = "ocaml_lex"
	lexExt    = ".mll"
	lexSuffix = "_lex"
)

var (
	charLiteral  = regexp.MustCompile(`^'(\\(x[0-9a-fA-F]{2}|o[0-7]{3}|[0-9]{3}|.)|[^\\'\n])'`)
	quotedString = regexp.MustCompile(`^\{([a-z_]*)\|`)
)

type lexers struct {
	rules   []*rule.Rule
	sources map[string]string
}

func readLexers(args language.GenerateArgs, present map[string]bool) lexers {
	out := lexers{sources: make(map[string]string)}
	made := common.RuleOutputs(args.OtherGen...)
	for _, file := range slices.Sorted(slices.Values(args.RegularFiles)) {
		stem, lex := strings.CutSuffix(file, lexExt)
		if !lex || !isModuleName(stem) {
			continue
		}
		name, target := stem+lexSuffix, stem+sourceExt
		for _, r := range existingRules(args) {
			if r.Kind() == lexKind && r.AttrString("src") == file && r.AttrString("out") != "" {
				name, target = r.Name(), r.AttrString("out")
			}
		}
		if present[target] || made[target] {
			continue
		}
		r := rule.NewRule(lexKind, name)
		r.SetAttr("src", file)
		r.SetAttr("out", target)
		out.rules = append(out.rules, r)
		out.sources[target] = file
	}
	return out
}

func lexedOutput(args language.GenerateArgs, name, otherwise string) string {
	for _, r := range existingRules(args) {
		if r.Kind() == lexKind && r.Name() == name && r.AttrString("out") != "" {
			return r.AttrString("out")
		}
	}
	return otherwise
}

func lexerModules(args language.GenerateArgs, file string, otherwise []string) []string {
	var names []string
	for _, r := range existingRules(args) {
		if r.Kind() == ModuleKind && enters(args, r, file) {
			names = append(names, r.Name())
		}
	}
	if len(names) == 0 {
		return otherwise
	}
	return names
}

func (l lexers) read(dir, file string) ([]byte, error) {
	source, lexed := l.sources[file]
	if !lexed {
		return common.ReadOptional(filepath.Join(dir, file))
	}
	content, err := common.ReadOptional(filepath.Join(dir, source))
	if !lexerWellFormed(content) {
		broken.Note(content)
	}
	return lexerCode(content), err
}

var lexerStart = regexp.MustCompile(`\A(?:\s|\(\*(?s:.*?)\*\))*(?:\{|let\b|rule\b|refill\b|\z)`)

func lexerWellFormed(content []byte) bool { return lexerStart.Match(content) }

func lexerCode(content []byte) []byte {
	var blocks [][]byte
	depth, comments, start := 0, 0, 0
	for i := 0; i < len(content); i++ {
		rest := content[i:]
		switch {
		case bytes.HasPrefix(rest, []byte("(*")):
			comments++
			i++
		case comments > 0 && bytes.HasPrefix(rest, []byte("*)")):
			comments--
			i++
		case rest[0] == '"':
			for i++; i < len(content) && content[i] != '"'; i++ {
				if content[i] == '\\' {
					i++
				}
			}
		case rest[0] == '\'':
			i += max(len(charLiteral.Find(rest))-1, 0)
		case comments > 0:
		case quotedString.Match(rest):
			opening := quotedString.FindSubmatch(rest)
			closing := slices.Concat([]byte("|"), opening[1], []byte("}"))
			end := bytes.Index(rest[len(opening[0]):], closing)
			if end < 0 {
				i = len(content)
				break
			}
			i += len(opening[0]) + end + len(closing) - 1
		case rest[0] == '{':
			if depth == 0 {
				start = i + 1
			}
			depth++
		case rest[0] == '}' && depth > 0:
			depth--
			if depth == 0 {
				blocks = append(blocks, content[start:i])
			}
		}
	}
	return bytes.Join(blocks, []byte("\n;;\n"))
}
