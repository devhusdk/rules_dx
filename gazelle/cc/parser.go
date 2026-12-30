package cc

import (
	"bytes"
	"fmt"
	"maps"
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	"github.com/odvcencio/gotreesitter/grammars/cpp"
)

type SystemInclude struct {
	Path        string
	Conditional bool
}

type lexed struct {
	code        []byte
	quoted      []string
	conditional map[string]bool
	systems     []SystemInclude
	main        bool
	fuzzes      bool
}

type lexCache map[string]lexed

var testFrameworkDirs = []string{"catch2/", "doctest/", "gmock/", "gtest/"}

func (l lexed) runsTests() bool {
	return l.main || slices.ContainsFunc(slices.Concat(l.quoted, l.systemPaths()), func(include string) bool {
		return slices.ContainsFunc(testFrameworkDirs, func(dir string) bool { return strings.HasPrefix(include, dir) })
	})
}

func (c lexCache) get(content []byte) lexed {
	if l, ok := c[string(content)]; ok {
		return l
	}
	l := lex(content)
	c[string(content)] = l
	return l
}

func lex(content []byte) lexed {
	s := strings.ReplaceAll(string(content), "\\\r\n", " ")
	s = strings.ReplaceAll(s, "\\\n", " ")
	src := []byte(s + "\n")
	code := []byte(s)
	mask := func(n *treesitter.Node) {
		end := int(n.EndByte())
		for end > int(n.StartByte()) && end <= len(code) && (code[end-1] == '\n' || code[end-1] == '\r') {
			end--
		}
		for k := int(n.StartByte()); k < end && k < len(code); k++ {
			if code[k] != '\n' {
				code[k] = ' '
			}
		}
	}
	tree := treesitter.ParsePartial(cpp.Language(), src)
	defer tree.Release()
	if tree.HasError || tree.Root == nil {
		return scanLex(content)
	}
	set := make(map[string]bool)
	var systems []SystemInclude
	var includes []*treesitter.Node
	var mains []int
	var fuzzers []int
	var visit func(n *treesitter.Node, top bool)
	visit = func(n *treesitter.Node, top bool) {
		typ := tree.Type(n)
		switch typ {
		case "comment", "string_literal", "raw_string_literal", "char_literal":
			mask(n)
			return
		case "preproc_include":
			if atLineStart(src, int(n.StartByte())) {
				includes = append(includes, n)
				return
			}
		case "function_definition":
			if !top {
				break
			}
			switch definedName(tree, n) {
			case "main":
				mains = append(mains, int(n.StartByte()))
			case fuzzEntry:
				fuzzers = append(fuzzers, int(n.StartByte()))
			}
		}
		childTop := top && topLevelContainers[typ]
		for _, c := range n.Children() {
			visit(c, childTop)
		}
	}
	visit(tree.Root, true)
	always := unconditional(code)
	for _, n := range includes {
		collectInclude(tree, n, always[n.StartByte()] == ' ', set, &systems)
		mask(n)
	}
	compiled := func(at int) bool { return always[at] != ' ' }
	return lexed{code: code, quoted: slices.Sorted(maps.Keys(set)), conditional: set, systems: systems, main: slices.ContainsFunc(mains, compiled), fuzzes: slices.ContainsFunc(fuzzers, compiled)}
}

var moduleDeclRe = regexp.MustCompile(`(?m)^(?:export[ \t]+)?(?:module|import)(?:[ \t]+[A-Za-z_][\w.]*(?:[ \t]*:[ \t]*[A-Za-z_][\w.]*)?|[ \t]*:[ \t]*[A-Za-z_][\w.]*|[ \t]*<[^>\n]+>)[ \t]*;`)

func (l lexed) usesModules() bool { return moduleDeclRe.Match(unconditional(l.code)) }

var benchmarkMainRe = regexp.MustCompile(`(?m)^[ \t]*BENCHMARK_MAIN[ \t]*\(`)

var nvbenchMainRe = regexp.MustCompile(`(?m)^[ \t]*NVBENCH_MAIN\b`)

func (l lexed) includesBenchmark() bool {
	const header = "benchmark/benchmark.h"
	return slices.Contains(l.quoted, header) || slices.Contains(l.systemPaths(), header)
}

func (l lexed) benchmarks() bool { return l.includesBenchmark() && l.runs() }

func (l lexed) includesNvbench() bool {
	nvbench := func(header string) bool { return strings.HasPrefix(header, "nvbench/") }
	return slices.ContainsFunc(l.quoted, nvbench) || slices.ContainsFunc(l.systemPaths(), nvbench)
}

func (l lexed) nvbenchmarks() bool {
	return l.includesNvbench() && (l.main || nvbenchMainRe.Match(unconditional(l.code)))
}

func (l lexed) runs() bool {
	return l.main || l.includesBenchmark() && benchmarkMainRe.Match(unconditional(l.code))
}

var topLevelContainers = map[string]bool{
	"translation_unit":      true,
	"linkage_specification": true,
	"declaration_list":      true,
	"preproc_if":            true,
	"preproc_ifdef":         true,
	"preproc_else":          true,
	"preproc_elif":          true,
	"preproc_elifdef":       true,
}

var directiveRe = regexp.MustCompile(`^\s*#\s*(\w+)\s*(.*?)\s*$`)

var notDefinedRe = regexp.MustCompile(`^!\s*defined\s*\(?\s*(\w+)\s*\)?$`)

func unconditional(code []byte) []byte {
	out := slices.Clone(code)
	var conditional []bool
	guard := ""
	for line := range bytes.Lines(out) {
		var word, arg string
		if m := directiveRe.FindSubmatch(line); m != nil {
			word, arg = string(m[1]), string(m[2])
		}
		if guard != "" && len(bytes.TrimSpace(line)) > 0 {
			if name, _, _ := strings.Cut(arg, " "); word == "define" && name == guard {
				conditional[len(conditional)-1] = false
			}
			guard = ""
		}
		switch word {
		case "if", "ifdef", "ifndef":
			conditional = append(conditional, true)
			if m := notDefinedRe.FindStringSubmatch(arg); word == "if" && m != nil {
				guard = m[1]
			} else if word == "ifndef" {
				guard = arg
			}
		case "else", "elif", "elifdef", "elifndef":
			if len(conditional) > 0 {
				conditional[len(conditional)-1] = true
			}
		case "endif":
			if len(conditional) > 0 {
				conditional = conditional[:len(conditional)-1]
			}
		}
		if slices.Contains(conditional, true) {
			for i := range line {
				if line[i] != '\n' {
					line[i] = ' '
				}
			}
		}
	}
	return out
}

func (l lexed) neverCompiles() bool {
	var branches []bool
	depth, sawElse := 0, false
	for line := range bytes.Lines(l.code) {
		m := directiveRe.FindSubmatch(line)
		if m == nil {
			continue
		}
		switch string(m[1]) {
		case "if", "ifdef", "ifndef":
			if depth == 0 {
				branches, sawElse = []bool{false}, false
			}
			depth++
		case "else", "elif", "elifdef", "elifndef":
			if depth == 1 {
				branches = append(branches, false)
				sawElse = sawElse || string(m[1]) == "else"
			}
		case "endif":
			depth--
			if depth == 0 && sawElse && !slices.Contains(branches, false) {
				return true
			}
		case "error":
			if depth == 0 {
				return true
			}
			if depth == 1 {
				branches[len(branches)-1] = true
			}
		}
	}
	return false
}

const fuzzEntry = "LLVMFuzzerTestOneInput"

func (l lexed) drivesFuzzer() bool {
	return l.main && !l.fuzzes && bytes.Contains(unconditional(l.code), []byte(fuzzEntry))
}

func definedName(tree *treesitter.Tree, fn *treesitter.Node) string {
	for _, c := range fn.Children() {
		if tree.Type(c) != "function_declarator" {
			continue
		}
		for _, d := range c.Children() {
			if tree.Type(d) == "identifier" {
				return tree.Text(d)
			}
		}
	}
	return ""
}

func noteQuoted(set map[string]bool, name string, conditional bool) {
	was, seen := set[name]
	set[name] = conditional && (was || !seen)
}

func collectInclude(tree *treesitter.Tree, n *treesitter.Node, conditional bool, set map[string]bool, systems *[]SystemInclude) {
	for _, c := range n.Children() {
		switch tree.Type(c) {
		case "string_literal":
			text := tree.Text(c)
			if len(text) < 2 || text[0] != '"' || text[len(text)-1] != '"' {
				return
			}
			if raw := strings.TrimSpace(text[1 : len(text)-1]); raw != "" {
				noteQuoted(set, path.Clean(raw), conditional)
			}
			return
		case "system_lib_string":
			text := tree.Text(c)
			if len(text) < 2 || text[0] != '<' || text[len(text)-1] != '>' {
				return
			}
			if raw := strings.TrimSpace(text[1 : len(text)-1]); raw != "" {
				*systems = append(*systems, SystemInclude{Path: path.Clean(raw), Conditional: conditional})
			}
			return
		}
	}
}

var qtHeaderRe = regexp.MustCompile(`^Qt[A-Z][A-Za-z]*$`)

func IsQtInclude(p string) bool {
	first, _, _ := strings.Cut(p, "/")
	return qtHeaderRe.MatchString(first)
}

var qtModuleTargets = map[string]string{
	"QtCore":           "core",
	"QtGui":            "gui",
	"QtWidgets":        "widgets",
	"QtNetwork":        "network",
	"QtTest":           "test",
	"QtQml":            "qml",
	"QtQmlIntegration": "qml",
	"QtQuick":          "quick",
	"QtQuickTest":      "quick_test",
}

func qtModules(parsed lexCache, contents map[string][]byte) ([]string, error) {
	set := map[string]bool{"core": true}
	for _, name := range slices.Sorted(maps.Keys(contents)) {
		for _, inc := range parsed.get(contents[name]).systems {
			if !IsQtInclude(inc.Path) {
				continue
			}
			first, _, _ := strings.Cut(inc.Path, "/")
			target, ok := qtModuleTargets[first]
			if !ok {
				return nil, fmt.Errorf("%s: include <%s> has no Qt module mapping", name, inc.Path)
			}
			set[target] = true
		}
	}
	modules := slices.Sorted(maps.Keys(set))
	return modules, nil
}

var qtMetaRe = regexp.MustCompile(`\b(Q_OBJECT|Q_GADGET|Q_NAMESPACE)\b`)

var qtTestMainRe = regexp.MustCompile(`\bQTEST(_GUILESS|_APPLESS)?_MAIN\s*\(`)

func (l lexed) definesQtMeta() bool { return qtMetaRe.Match(l.code) }

func (l lexed) definesQtTest() bool { return qtTestMainRe.Match(l.code) }

func usesQt(parsed lexCache, contents map[string][]byte) bool {
	for _, content := range contents {
		for _, inc := range parsed.get(content).systems {
			if IsQtInclude(inc.Path) {
				return true
			}
		}
	}
	return false
}

var entryRe = regexp.MustCompile(`(^|[^A-Za-z0-9_])(ANativeActivity_onCreate|JNI_OnLoad|Java_[A-Za-z0-9_]+)\s*\(([^()]*)\)\s*\{`)

func (l lexed) definesAndroidEntry() bool { return entryRe.Match(l.code) }

func atLineStart(b []byte, pos int) bool {
	for j := pos - 1; j >= 0 && b[j] != '\n'; j-- {
		if b[j] != ' ' && b[j] != '\t' && b[j] != '\r' {
			return false
		}
	}
	return true
}
