package fsharp

import (
	"bytes"
	"maps"
	"regexp"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/broken"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/fsharp"
)

var grammar = sync.OnceValue(func() *ts.Language { return fsharp.Language() })

type sourceFacts struct {
	decl    topDecl
	hasDecl bool
	opens   []string
}

func blankOpenTypeArgs(content, masked []byte) []byte {
	out := bytes.Clone(content)
	for _, m := range openTypeArgsRe.FindAllSubmatchIndex(masked, -1) {
		for i := m[2]; i < m[3]; i++ {
			out[i] = ' '
		}
	}
	return out
}

func treeOpenPaths(tree *treesitter.Tree, masked []byte) []string {
	var out []string
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if tree.Type(n) != "import_decl" {
			return true
		}
		if path := tree.FirstChild(n, "long_identifier"); path != nil && masked[n.StartByte()] != ' ' {
			out = append(out, tree.Dotted(path))
		}
		return false
	})
	return out
}

func treeTopDecl(tree *treesitter.Tree, masked []byte) (topDecl, bool) {
	if tree.Root == nil {
		return topDecl{}, false
	}
	for _, d := range tree.Root.Children() {
		k := tree.Type(d)
		if k != "namespace" && k != "named_module" {
			continue
		}
		if name := tree.FirstChild(d, "long_identifier"); name != nil {
			return topDecl{namespace: k == "namespace", name: tree.Dotted(name)}, true
		}
		break
	}
	return parseTopDecl(strings.Split(string(masked), "\n"))
}

const GlobalPackage = "global"

var (
	attrPrefixRe   = regexp.MustCompile(`^\[<.*?>\]\s*`)
	namespaceRe    = regexp.MustCompile(`^namespace\s+(?:rec\s+)?([A-Za-z_]\w*(?:\.\w+)*)\s*$`)
	topModuleRe    = regexp.MustCompile(`^module\s+(?:(?:public|internal|private)\s+)?(?:rec\s+)?([A-Za-z_]\w*(?:\.\w+)*)\s*$`)
	declRe         = regexp.MustCompile(`^(type|and|exception|module|let|open|namespace)\b\s*(?:\[<.*?>\]\s*)?(?:(?:public|internal|private)\s+)?(?:rec\s+)?(?:\[<.*?>\]\s*)?([A-Za-z_]\w*)?(.*)$`)
	declarationRe  = regexp.MustCompile(`^(?:\[<.*?>\]\s*)*(?:namespace\s|module\s[^=]*$)`)
	statementRe    = regexp.MustCompile(`^[A-Za-z_(\[]`)
	openTypeArgsRe = regexp.MustCompile(`(?m)^[ \t]*open[ \t]+type[ \t]+[^<\n]+(<.*>)`)
	headerSkipRe   = regexp.MustCompile(`(?m)^\s*(?:open|namespace)\b.*$|^module\s+(?:(?:public|internal|private)\s+)?(?:rec\s+)?[A-Za-z_]\w*(?:\.\w+)*\s*$`)
)

func Parse(content []byte) common.ParsedSource {
	content = common.StripBOM(content)
	masked := common.MaskFSharpStyle(content)
	tree := treesitter.ParsePartial(grammar(), blankOpenTypeArgs(content, masked))
	defer tree.Release()
	if tree.HasError {
		broken.Note(content)
	}
	decl, ok := treeTopDecl(tree, masked)
	facts := sourceFacts{decl: decl, hasDecl: ok, opens: treeOpenPaths(tree, masked)}
	main := treeDefinesMain(tree) || !ok && isTopLevelProgram(masked)
	var packages []string
	if module := facts.topModule(); strings.Contains(module, ".") {
		packages = []string{facts.pkg(), module}
	}
	return common.ParsedSource{
		Package:  facts.pkg(),
		Packages: packages,
		Main:     main,
		Tests:    treeHasTests(tree) || runsExpecto(tree, facts.opens, main),
		Imports:  importSet(facts.opens),
		Facts:    facts,
	}
}

func importSet(paths []string) []string {
	set := make(map[string]struct{})
	for _, dotted := range paths {
		if dotted = strings.TrimSpace(dotted); dotted != "" {
			set[dotted] = struct{}{}
		}
	}
	return slices.Sorted(maps.Keys(set))
}

func namespaceCandidates(name string) []string {
	if IsStdLib(name) {
		return nil
	}
	parts := strings.Split(name, ".")
	var out []string
	for i := len(parts) - 1; i >= 1; i-- {
		out = append(out, strings.Join(parts[:i], "."))
	}
	if len(parts) > 1 {
		out = append(out, parts[len(parts)-1])
	}
	return out
}

func (f sourceFacts) localOpens() []string {
	set := make(map[string]struct{})
	for _, dotted := range f.opens {
		if !IsStdLib(dotted) {
			set[dotted] = struct{}{}
		}
	}
	return slices.Sorted(maps.Keys(set))
}

func (f sourceFacts) topModule() string {
	if f.hasDecl && !f.decl.namespace {
		return f.decl.name
	}
	return ""
}

func localOpenKeys(dotted, pkg string) []string {
	keys := []string{dotted}
	if id := normalizeImport(dotted); id != dotted {
		keys = append(keys, id)
	}
	chain := strings.Split(dotted, ".")
	if pkg != "" && pkg != GlobalPackage {
		if prefix := strings.Split(pkg, "."); len(chain) > len(prefix) && hasPrefix(chain, prefix) {
			chain = chain[len(prefix):]
		}
	}
	if head := chain[0]; head != dotted && head != keys[len(keys)-1] {
		keys = append(keys, head)
	}
	return keys
}

type topDecl struct {
	namespace bool
	name      string
}

func maskedLines(content []byte) []string {
	return strings.Split(string(common.MaskFSharpStyle(common.StripBOM(content))), "\n")
}

func parseTopDecl(lines []string) (topDecl, bool) {
	for _, line := range lines {
		line = strings.TrimRight(line, " \t\r")
		trimmed := strings.TrimSpace(line)
		if trimmed == "" || strings.HasPrefix(trimmed, "#") {
			continue
		}
		rest := attrPrefixRe.ReplaceAllString(line, "")
		if rest == "" {
			continue
		}
		if m := namespaceRe.FindStringSubmatch(rest); m != nil {
			return topDecl{namespace: true, name: m[1]}, true
		}
		if m := topModuleRe.FindStringSubmatch(rest); m != nil {
			return topDecl{name: m[1]}, true
		}
		return topDecl{}, false
	}
	return topDecl{}, false
}

func (f sourceFacts) pkg() string {
	if !f.hasDecl {
		return GlobalPackage
	}
	if f.decl.namespace {
		return f.decl.name
	}
	if i := strings.LastIndex(f.decl.name, "."); i >= 0 {
		return f.decl.name[:i]
	}
	return GlobalPackage
}

func ParseDeclaredNames(content []byte) []string {
	lines := maskedLines(content)
	set := make(map[string]struct{})
	if decl, ok := parseTopDecl(lines); ok && !decl.namespace {
		name := decl.name
		if i := strings.LastIndex(name, "."); i >= 0 {
			name = name[i+1:]
		}
		set[name] = struct{}{}
		return slices.Sorted(maps.Keys(set))
	} else if !ok {
		return nil
	}
	inType := false
	for _, line := range lines {
		line = strings.TrimRight(line, " \t\r")
		if line == "" || line[0] == ' ' || line[0] == '\t' {
			continue
		}
		line = attrPrefixRe.ReplaceAllString(line, "")
		m := declRe.FindStringSubmatch(line)
		if m == nil {
			continue
		}
		keyword, name, tail := m[1], m[2], m[3]
		switch keyword {
		case "type", "exception":
			inType = keyword == "type"
			if name != "" {
				set[name] = struct{}{}
			}
		case "and":
			if inType && name != "" {
				set[name] = struct{}{}
			}
		case "module":
			inType = false
			if name != "" && strings.HasPrefix(strings.TrimSpace(tail), "=") {
				set[name] = struct{}{}
			}
		default:
			inType = false
		}
	}
	return slices.Sorted(maps.Keys(set))
}

func ParseReferencedNames(content []byte, pkg string) []string {
	text := headerSkipRe.ReplaceAllStringFunc(string(common.MaskFSharpStyle(common.StripBOM(content))), func(s string) string {
		return strings.Repeat(" ", len(s))
	})
	var prefix []string
	if pkg != "" && pkg != GlobalPackage {
		prefix = strings.Split(pkg, ".")
	}
	set := make(map[string]struct{})
	for i := 0; i < len(text); {
		c := text[i]
		if isDigit(c) {
			for i < len(text) && isIdentByte(text[i]) {
				i++
			}
			continue
		}
		if !isIdentStart(c) {
			i++
			continue
		}
		start := i
		var chain []string
		for {
			j := i
			for j < len(text) && isIdentByte(text[j]) {
				j++
			}
			chain = append(chain, text[i:j])
			i = j
			if i+1 < len(text) && text[i] == '.' && isIdentStart(text[i+1]) {
				i++
				continue
			}
			break
		}
		if start > 0 && (text[start-1] == '.' || text[start-1] == '\'') {
			continue
		}
		if len(chain) > len(prefix) && hasPrefix(chain, prefix) {
			chain = chain[len(prefix):]
		}
		set[chain[0]] = struct{}{}
	}
	return slices.Sorted(maps.Keys(set))
}

func hasPrefix(chain, prefix []string) bool {
	if len(prefix) == 0 {
		return false
	}
	for i, p := range prefix {
		if chain[i] != p {
			return false
		}
	}
	return true
}

func isDigit(c byte) bool { return c >= '0' && c <= '9' }

func isIdentStart(c byte) bool {
	return c == '_' || c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z'
}

func isIdentByte(c byte) bool { return isIdentStart(c) || isDigit(c) || c == '\'' }

func treeDefinesMain(tree *treesitter.Tree) bool {
	found := false
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if found {
			return false
		}
		if tree.Type(n) == "attribute" {
			name := strings.TrimSpace(tree.Dotted(n))
			found = strings.TrimSuffix(name[strings.LastIndex(name, ".")+1:], "Attribute") == "EntryPoint"
			return false
		}
		return true
	})
	return found
}

func runsExpecto(tree *treesitter.Tree, opens []string, main bool) bool {
	return slices.Contains(opens, "Expecto") && (main || hasAttribute(tree, func(name string) bool {
		return slices.Contains([]string{"Tests", "FTests", "PTests"}, name[strings.LastIndex(name, ".")+1:])
	}))
}

func treeHasTests(tree *treesitter.Tree) bool {
	return hasAttribute(tree, common.IsTestAttribute)
}

func hasAttribute(tree *treesitter.Tree, matches func(name string) bool) bool {
	found := false
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if found {
			return false
		}
		if tree.Type(n) == "attribute" {
			name, _, _ := strings.Cut(tree.Text(n), "(")
			found = matches(strings.TrimSpace(name))
			return false
		}
		return true
	})
	return found
}

func isTopLevelProgram(masked []byte) bool {
	code := false
	for line := range strings.SplitSeq(string(masked), "\n") {
		if declarationRe.MatchString(line) {
			return false
		}
		code = code || statementRe.MatchString(line) && !strings.HasPrefix(line, "open ")
	}
	return code
}

func normalizeImport(dotted string) string {
	return common.NormalizeDotted(dotted, IsStdLib)
}
