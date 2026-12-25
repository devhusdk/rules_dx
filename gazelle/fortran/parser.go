package fortran

import (
	"fmt"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	fixedFormTextStart = 6
	fixedFormTextEnd   = 72
)

var (
	moduleStatement    = regexp.MustCompile(`(?i)^module\s+(\w+)$`)
	submoduleStatement = regexp.MustCompile(`(?i)^submodule\s*\(\s*(\w+)\s*(?::\s*\w+\s*)?\)\s*\w+$`)
	useStatement       = regexp.MustCompile(`(?i)^use(?:\s*,\s*(\w+)\s*::\s*|\s*::\s*|\s+)(\w+)\s*(?:,.*)?$`)
	programStatement   = regexp.MustCompile(`(?i)^program\s+\w+$`)
	includeLine        = regexp.MustCompile(`(?i)^include\s*(?:'([^']+)'|"([^"]+)")$`)
	conditionStart     = regexp.MustCompile(`^#\s*if(?:n?def)?\b`)
	conditionEnd       = regexp.MustCompile(`^#\s*endif\b`)
	includeDirective   = regexp.MustCompile(`^#\s*include\s*"([^"]+)"`)
)

var intrinsicModules = []string{"iso_c_binding", "iso_fortran_env", "ieee_arithmetic", "ieee_exceptions", "ieee_features"}

type reference struct {
	name    string
	guarded bool
}

type fileFacts struct {
	modules  []string
	uses     []reference
	includes []reference
	program  bool
}

func readFacts(dir, name string) (fileFacts, error) {
	content, err := common.ReadOptional(filepath.Join(dir, filepath.FromSlash(name)))
	if err != nil {
		return fileFacts{}, err
	}
	return analyze(dir, content, isFixedForm(name))
}

func analyze(dir string, content []byte, fixed bool) (fileFacts, error) {
	facts := scan(content, fixed)
	for i := 0; i < len(facts.includes); i++ {
		include := facts.includes[i]
		included, err := common.ReadOptional(filepath.Join(dir, filepath.FromSlash(include.name)))
		if err != nil {
			return fileFacts{}, fmt.Errorf("read %s: %w", include.name, err)
		}
		nested := scan(included, fixed)
		for _, name := range nested.modules {
			if !slices.Contains(facts.modules, name) {
				facts.modules = append(facts.modules, name)
			}
		}
		for _, use := range nested.uses {
			facts.uses = addReference(facts.uses, use.name, use.guarded || include.guarded)
		}
		for _, ref := range nested.includes {
			facts.includes = addReference(facts.includes, ref.name, ref.guarded || include.guarded)
		}
		facts.program = facts.program || nested.program
	}
	facts.uses = slices.DeleteFunc(facts.uses, func(use reference) bool { return slices.Contains(facts.modules, use.name) })
	return facts, nil
}

func addReference(refs []reference, name string, guarded bool) []reference {
	if ref := (reference{name: name, guarded: guarded}); !slices.Contains(refs, ref) {
		return append(refs, ref)
	}
	return refs
}

func names(refs []reference) []string {
	out := make([]string, 0, len(refs))
	for _, ref := range refs {
		if !slices.Contains(out, ref.name) {
			out = append(out, ref.name)
		}
	}
	return out
}

func scan(content []byte, fixed bool) fileFacts {
	s := statementScanner{}
	text := strings.TrimPrefix(string(content), "\ufeff")
	directive := false
	depth := 0
	for line := range strings.Lines(text) {
		line = strings.TrimRight(line, "\r\n")
		if directive || strings.HasPrefix(line, "#") {
			if !directive {
				switch m := includeDirective.FindStringSubmatch(line); {
				case m != nil:
					s.facts.includes = addReference(s.facts.includes, m[1], depth > 0)
				case conditionStart.MatchString(line):
					depth++
				case conditionEnd.MatchString(line):
					depth = max(depth-1, 0)
				}
				s.inCondition = depth > 0
			}
			directive = strings.HasSuffix(line, `\`)
			continue
		}
		if fixed {
			s.fixedLine(line)
		} else {
			s.freeLine(line)
		}
	}
	s.end()
	return s.facts
}

type statementScanner struct {
	facts       fileFacts
	statement   strings.Builder
	quote       byte
	continued   bool
	inCondition bool
	guarded     bool
}

func (s *statementScanner) freeLine(line string) {
	line = strings.TrimSpace(line)
	if line == "" || line[0] == '!' {
		return
	}
	if !s.continued {
		s.end()
		s.guarded = s.inCondition
	} else if rest, joined := strings.CutPrefix(line, "&"); joined {
		line = rest
	} else {
		s.statement.WriteByte(' ')
	}
	s.continued = false
	s.add(line, true)
}

func (s *statementScanner) fixedLine(line string) {
	if line == "" || strings.ContainsRune("cCdD*!", rune(line[0])) {
		return
	}
	continues := false
	label, text, tabbed := strings.Cut(line, "\t")
	if tabbed && len(label) < fixedFormTextStart {
		if text != "" && text[0] >= '1' && text[0] <= '9' {
			continues, text = true, text[1:]
		}
	} else {
		if len(line) < fixedFormTextStart {
			return
		}
		mark := line[fixedFormTextStart-1]
		continues = mark != ' ' && mark != '0'
		text = line[fixedFormTextStart:min(len(line), fixedFormTextEnd)]
	}
	if !continues {
		if trimmed := strings.TrimSpace(text); trimmed == "" || trimmed[0] == '!' {
			return
		}
		s.end()
		s.guarded = s.inCondition
	}
	s.add(text, false)
}

func (s *statementScanner) add(text string, free bool) {
	for i := 0; i < len(text); i++ {
		c := text[i]
		if free && c == '&' {
			rest := strings.TrimSpace(text[i+1:])
			if rest == "" || s.quote == 0 && rest[0] == '!' {
				s.continued = true
				return
			}
		}
		switch {
		case s.quote != 0:
			if c == s.quote {
				s.quote = 0
			}
		case c == '!':
			return
		case c == ';':
			s.end()
			continue
		case c == '\'' || c == '"':
			s.quote = c
		}
		s.statement.WriteByte(c)
	}
}

func (s *statementScanner) end() {
	s.facts.record(strings.TrimSpace(s.statement.String()), s.guarded)
	s.statement.Reset()
	s.quote = 0
}

func (f *fileFacts) record(statement string, guarded bool) {
	for _, m := range moduleStatement.FindAllStringSubmatch(statement, 1) {
		f.modules = append(f.modules, strings.ToLower(m[1]))
	}
	for _, m := range submoduleStatement.FindAllStringSubmatch(statement, 1) {
		f.uses = addReference(f.uses, strings.ToLower(m[1]), guarded)
	}
	for _, m := range useStatement.FindAllStringSubmatch(statement, 1) {
		nature, name := strings.ToLower(m[1]), strings.ToLower(m[2])
		if nature != "intrinsic" && (nature != "" || !slices.Contains(intrinsicModules, name)) {
			f.uses = addReference(f.uses, name, guarded)
		}
	}
	for _, m := range includeLine.FindAllStringSubmatch(statement, 1) {
		f.includes = addReference(f.includes, m[1]+m[2], guarded)
	}
	f.program = f.program || programStatement.MatchString(statement)
}
