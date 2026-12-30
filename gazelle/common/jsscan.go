package common

import (
	"bytes"
	"path"
	"regexp"
	"slices"
	"sort"
	"strings"
	"sync"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common/broken"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/tsx"
	"github.com/odvcencio/gotreesitter/grammars/typescript"
)

var (
	tsxGrammar = sync.OnceValue(func() *ts.Language { return tsx.Language() })
	tsGrammar  = sync.OnceValue(func() *ts.Language { return typescript.Language() })
)

func parseJS(src []byte) (*treesitter.Tree, *ts.Language) {
	tree := treesitter.ParsePartial(tsxGrammar(), src)
	if tree.HasError {
		alt := treesitter.ParsePartial(tsGrammar(), src)
		if !alt.HasError {
			tree.Release()
			return alt, tsGrammar()
		}
		alt.Release()
		broken.Note(src)
	}
	return tree, tsxGrammar()
}

var typesReference = regexp.MustCompile(`^///\s*<reference\s+types\s*=\s*["']([^"']+)["']`)

var jsxImportSourcePragma = regexp.MustCompile(`@jsxImportSource\s+([^\s*]+)`)

var jsxNodes = []string{"jsx_element", "jsx_self_closing_element"}

func scanJSX(src []byte) (used bool, source string) {
	tree, lang := parseJS(src)
	defer tree.Release()
	if tree.Root == nil {
		return false, ""
	}
	treesitter.Walk(tree.Root, func(n *treesitter.Node) bool {
		switch kind := n.Type(lang); {
		case kind == "comment":
			if found := jsxImportSourcePragma.FindStringSubmatch(treesitter.Text(n, src)); found != nil {
				source = found[1]
			}
		case slices.Contains(jsxNodes, kind):
			used = true
		}
		return true
	})
	return used, source
}

var jsFunctions = []string{"arrow_function", "function_declaration", "function_expression", "generator_function", "generator_function_declaration", "method_definition"}

func Scan(src []byte, add func(ref ImportRef)) {
	src = bytes.TrimPrefix(src, []byte("\xef\xbb\xbf"))
	tree, lang := parseJS(src)
	defer tree.Release()
	if tree.Root == nil {
		return
	}
	emit := func(n *treesitter.Node, found ImportRef) {
		if spec, _, ok := parseQuoted(src, int(n.StartByte())); ok {
			found.Spec = spec
			add(found)
		}
	}
	var visit func(root *treesitter.Node, caught bool)
	step := func(n *treesitter.Node, caught bool) bool {
		switch kind := n.Type(lang); kind {
		case "comment":
			if found := typesReference.FindStringSubmatch(treesitter.Text(n, src)); found != nil {
				add(ImportRef{Spec: found[1], TypeOnly: true, Optional: true})
			}
		case "try_statement":
			if n.ChildByFieldName("handler", lang) == nil {
				return true
			}
			for _, part := range n.Children() {
				visit(part, caught || part.Type(lang) == "statement_block")
			}
			return false
		case "import_statement", "export_statement":
			if s := n.ChildByFieldName("source", lang); s != nil {
				if !n.HasError() && s.Type(lang) == "string" {
					emit(s, ImportRef{TypeOnly: importsOnlyTypes(n, lang)})
				}
			} else if n.Type(lang) == "export_statement" {
				if repaired := exportRepair(n, src, lang); repaired != nil {
					emit(repaired, ImportRef{})
				}
			}
		case "import_require_clause":
			if s := n.ChildByFieldName("source", lang); s != nil && !n.HasError() && s.Type(lang) == "string" {
				emit(s, ImportRef{})
			}
		case "import_type":
			if s := firstNamed(n, lang); s != nil && s.Type(lang) == "string" {
				emit(s, ImportRef{TypeOnly: true})
			}
		case "call_expression":
			if s := callSpec(n, src, lang); s != nil {
				emit(s, ImportRef{Optional: caught})
			}
		case "new_expression":
			if spec := moduleURLSpec(n, src, lang); spec != "" {
				add(ImportRef{Spec: spec, Optional: caught || !startsWorker(n, src, lang)})
			}
		default:
			if caught && slices.Contains(jsFunctions, kind) {
				visit(n, false)
				return false
			}
		}
		return true
	}
	visit = func(root *treesitter.Node, caught bool) {
		treesitter.Walk(root, func(n *treesitter.Node) bool { return step(n, caught) })
	}
	visit(tree.Root, false)
	for _, found := range jsOwnPaths(src, false) {
		if path.Ext(found) != "" && !strings.HasPrefix(found, workingDir) {
			add(ImportRef{Spec: dotted(found), Optional: true})
		}
	}
}

func dotted(spec string) string {
	if strings.HasPrefix(spec, "../") {
		return spec
	}
	return "./" + spec
}

func ExportsNames(src []byte) bool {
	tree, lang := parseJS(src)
	defer tree.Release()
	return tree.Root != nil && slices.ContainsFunc(tree.Root.Children(), func(n *treesitter.Node) bool {
		if n.Type(lang) != "export_statement" {
			return false
		}
		clause := firstNamed(n, lang)
		return clause == nil || clause.Type(lang) != "export_clause" || firstNamed(clause, lang) != nil
	})
}

func importsOnlyTypes(n *treesitter.Node, lang *ts.Language) bool {
	marked := func(n *treesitter.Node) bool {
		return slices.ContainsFunc(n.Children(), func(c *treesitter.Node) bool { return !c.IsNamed() && c.Type(lang) == "type" })
	}
	if marked(n) {
		return true
	}
	clause := firstNamed(n, lang)
	if clause != nil && clause.Type(lang) == "import_clause" {
		clause = firstNamed(clause, lang)
	}
	if clause == nil || clause.Type(lang) != "named_imports" && clause.Type(lang) != "export_clause" {
		return false
	}
	named := 0
	for i := range clause.NamedChildCount() {
		c := clause.NamedChild(i)
		if c.Type(lang) == "comment" {
			continue
		}
		if !marked(c) {
			return false
		}
		named++
	}
	return named > 0
}

func callSpec(n *treesitter.Node, src []byte, lang *ts.Language) *treesitter.Node {
	fn := n.ChildByFieldName("function", lang)
	args := n.ChildByFieldName("arguments", lang)
	if fn == nil || args == nil || args.HasError() {
		return nil
	}
	name := treesitter.Text(fn, src)
	if !slices.Contains(jsLoaders, name) || strings.HasSuffix(name, ".resolve") && args.NamedChildCount() > 1 {
		return nil
	}
	if a := firstNamed(args, lang); a != nil && literalText(a, lang) {
		return a
	}
	return nil
}

const moduleURLBase = "import.meta.url"

func moduleURLSpec(n *treesitter.Node, src []byte, lang *ts.Language) string {
	fn := n.ChildByFieldName("constructor", lang)
	args := n.ChildByFieldName("arguments", lang)
	if fn == nil || args == nil || args.HasError() || treesitter.Text(fn, src) != "URL" || args.NamedChildCount() != 2 || treesitter.Text(args.NamedChild(1), src) != moduleURLBase {
		return ""
	}
	first := args.NamedChild(0)
	if !literalText(first, lang) {
		return ""
	}
	spec, _, ok := parseQuoted(src, int(first.StartByte()))
	if end := strings.IndexAny(spec, "?#"); end >= 0 {
		spec = spec[:end]
	}
	base := path.Base(spec)
	ext := path.Ext(base)
	if !ok || strings.HasPrefix(spec, "/") || strings.Contains(spec, ":") || strings.HasSuffix(spec, "/") || ext == "" || ext == "." || ext == base {
		return ""
	}
	if strings.HasPrefix(spec, "./") {
		return spec
	}
	return dotted(spec)
}

func startsWorker(n *treesitter.Node, src []byte, lang *ts.Language) bool {
	args := n.Parent()
	if args == nil || args.Parent() == nil {
		return false
	}
	fn := args.Parent().ChildByFieldName("constructor", lang)
	return fn != nil && slices.Contains([]string{"Worker", "SharedWorker"}, treesitter.Text(fn, src))
}

func firstNamed(n *treesitter.Node, lang *ts.Language) *treesitter.Node {
	for i := range n.NamedChildCount() {
		if c := n.NamedChild(i); c.Type(lang) != "comment" {
			return c
		}
	}
	return nil
}

func exportRepair(n *treesitter.Node, src []byte, lang *ts.Language) *treesitter.Node {
	count := n.NamedChildCount()
	if count == 0 {
		return nil
	}
	last := n.NamedChild(count - 1)
	next := n.NextSibling()
	if next == nil || next.Type(lang) != "expression_statement" {
		return nil
	}
	switch last.Type(lang) {
	case "import_alias":
		if last.NamedChildCount() != 2 || treesitter.Text(last.NamedChild(1), src) != "require" {
			return nil
		}
		if next.NamedChildCount() != 1 || next.NamedChild(0).Type(lang) != "parenthesized_expression" {
			return nil
		}
		p := next.NamedChild(0)
		if p.NamedChildCount() != 1 || p.NamedChild(0).Type(lang) != "string" {
			return nil
		}
		return p.NamedChild(0)
	case "export_clause":
		if next.NamedChildCount() != 1 {
			return nil
		}
		id := next.NamedChild(0)
		if id.Type(lang) != "identifier" || treesitter.Text(id, src) != "from" || next.EndByte() != id.EndByte() {
			return nil
		}
		str := next.NextSibling()
		if str == nil || str.Type(lang) != "expression_statement" || str.NamedChildCount() != 1 || str.NamedChild(0).Type(lang) != "string" {
			return nil
		}
		return str.NamedChild(0)
	}
	return nil
}

type ImportRef struct {
	Spec      string
	Root      string
	Ext       string
	ModuleExt string
	Relative  bool
	Optional  bool
	TypeOnly  bool
	Implied   bool
}

var JSModuleExts = []string{".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".mts", ".cts"}

func compiledNames(src string) []string {
	ext := path.Ext(src)
	compiled := strings.Replace(ext, "t", "j", 1)
	if compiled == ext || !slices.Contains(JSModuleExts, ext) || HasExt(src, declarationSuffixes) {
		return nil
	}
	stem := strings.TrimSuffix(src, ext)
	return []string{stem + compiled, stem + strings.TrimSuffix(compiled, "x")}
}

func relativeRef(dir, spec string, exts []string) (root, ext, moduleExt string) {
	spec = strings.TrimSpace(spec)
	trimmed := strings.TrimSuffix(spec, "/")
	if trimmed == "" {
		return "", "", ""
	}
	var joined string
	if strings.HasPrefix(spec, "/") {
		joined = strings.TrimPrefix(path.Clean(trimmed), "/")
		if joined == "" {
			return "", "", ""
		}
	} else {
		joined = path.Join(dir, trimmed)
		if joined == "." {
			return "index", "", ""
		}
		if strings.Trim(joined, "./") == "" {
			return joined, "", ""
		}
	}
	base := path.Base(joined)
	e := path.Ext(base)
	if e == "" || e == "." || e == base {
		return joined, "", ""
	}
	if slices.Contains(exts, e) {
		return strings.TrimSuffix(joined, e), "", e
	}
	return joined, e, ""
}

func ModuleIdentity(pkg, stem string) string {
	return path.Join(pkg, stem)
}

func isRelativeSpec(spec string) bool {
	spec = strings.TrimSpace(spec)
	return strings.HasPrefix(spec, ".") || strings.HasPrefix(spec, "/")
}

func ParseImportRefs(src []byte, dir string) []ImportRef {
	return parseRefs(src, dir, Scan)
}

func ParseSourceImportRefs(c *config.Config, name string, src []byte, dir string) []ImportRef {
	if !IsJSTestConfig(name) {
		return ParseImportRefs(src, dir)
	}
	return parseRefs(src, dir, func(src []byte, add func(ImportRef)) {
		Scan(src, add)
		ScanJSTestConfig(src, func(spec string) bool { return IsFile(c, path.Join(dir, spec)) }, func(spec string) { add(ImportRef{Spec: spec}) })
	})
}

func parseRefs(src []byte, dir string, scan func([]byte, func(ImportRef))) []ImportRef {
	refs := make(map[refKey]ImportRef)
	scan(src, func(found ImportRef) {
		spec := strings.TrimSpace(found.Spec)
		if spec == "" {
			return
		}
		relative := isRelativeSpec(spec)
		root, ext, moduleExt := spec, "", ""
		if relative {
			root, ext, moduleExt = relativeRef(dir, spec, JSModuleExts)
		}
		if root == "" {
			return
		}
		mergeRef(refs, refKey{root, moduleExt, relative}, ImportRef{Spec: spec, Root: root, Ext: ext, ModuleExt: moduleExt, Relative: relative, Optional: found.Optional, TypeOnly: found.TypeOnly})
	})
	out := make([]ImportRef, 0, len(refs))
	for _, ref := range refs {
		out = append(out, ref)
	}
	SortRefs(out)
	return out
}

var (
	assetComponentExts = []string{".vue", ".svelte", ".astro"}
	componentExts      = append(slices.Clone(assetComponentExts), ".mdx")
)

var refSetExts = slices.Concat(JSModuleExts, componentExts)

type RefSet struct {
	Dir  string
	refs map[refKey]ImportRef
}

type refKey struct {
	root, moduleExt string
	relative        bool
}

func mergeRef(refs map[refKey]ImportRef, key refKey, ref ImportRef) {
	if prev, ok := refs[key]; ok {
		prev.Optional = prev.Optional && ref.Optional
		prev.TypeOnly = prev.TypeOnly && ref.TypeOnly
		ref = prev
	}
	refs[key] = ref
}

func (s *RefSet) Add(found ImportRef) {
	spec := strings.TrimSpace(found.Spec)
	relative := isRelativeSpec(spec)
	root, ext, moduleExt := spec, "", ""
	if relative {
		root, ext, moduleExt = relativeRef(s.Dir, spec, refSetExts)
	}
	if root == "" {
		return
	}
	key := refKey{root, moduleExt, relative}
	if s.refs == nil {
		s.refs = make(map[refKey]ImportRef)
	}
	mergeRef(s.refs, key, ImportRef{Spec: spec, Root: root, Ext: ext, ModuleExt: moduleExt, Relative: relative, Optional: found.Optional, TypeOnly: found.TypeOnly})
}

func (s *RefSet) Refs() []ImportRef {
	var out []ImportRef
	for _, ref := range s.refs {
		out = append(out, ref)
	}
	SortRefs(out)
	return out
}

func SortRefs(refs []ImportRef) {
	sort.Slice(refs, func(i, j int) bool {
		if refs[i].Root != refs[j].Root {
			return refs[i].Root < refs[j].Root
		}
		if refs[i].ModuleExt != refs[j].ModuleExt {
			return refs[i].ModuleExt < refs[j].ModuleExt
		}
		return refs[i].Relative && !refs[j].Relative
	})
}

func RefRoots(refs []ImportRef) []string {
	var out []string
	for _, ref := range refs {
		out = append(out, ref.Root)
	}
	return out
}

func skipComment(src []byte, p int) (int, bool) {
	n := len(src)
	if p+1 >= n || src[p] != '/' {
		return p, false
	}
	switch src[p+1] {
	case '/':
		j := p + 2
		for j < n && src[j] != '\n' {
			j++
		}
		return j, true
	case '*':
		j := p + 2
		for j+1 < n && !(src[j] == '*' && src[j+1] == '/') {
			j++
		}
		if j+1 < n {
			return j + 2, true
		}
		return n, true
	}
	return p, false
}

func skipTrivia(src []byte, pos int) int {
	n := len(src)
	p := pos
	for p < n {
		c := src[p]
		if c == ' ' || c == '\t' || c == '\r' || c == '\n' {
			p++
			continue
		}
		if np, ok := skipComment(src, p); ok {
			p = np
			continue
		}
		return p
	}
	return p
}

func parseQuoted(src []byte, pos int) (string, int, bool) {
	n := len(src)
	quote := src[pos]
	k := pos + 1
	var b strings.Builder
	for k < n {
		c := src[k]
		if c == '\\' {
			if k+1 < n {
				b.WriteByte(src[k+1])
				k += 2
				continue
			}
			return "", pos + 1, false
		}
		if c == quote {
			return b.String(), k + 1, true
		}
		if c == '\n' {
			return "", pos + 1, false
		}
		b.WriteByte(c)
		k++
	}
	return "", pos + 1, false
}

func skipQuoted(src []byte, pos int) int {
	if _, next, ok := parseQuoted(src, pos); ok {
		return next
	}
	n := len(src)
	k := pos + 1
	for k < n && src[k] != '\n' {
		k++
	}
	return k
}

func skipTemplate(src []byte, pos int) int {
	n := len(src)
	j := pos + 1
	for j < n {
		if src[j] == '\\' {
			j += 2
			continue
		}
		if src[j] == '`' {
			return j + 1
		}
		if src[j] == '$' && j+1 < n && src[j+1] == '{' {
			j = skipSubstitution(src, j+2)
			continue
		}
		j++
	}
	return n
}

func skipSubstitution(src []byte, pos int) int {
	n := len(src)
	depth := 1
	j := pos
	for j < n && depth > 0 {
		c := src[j]
		if c == '{' {
			depth++
		} else if c == '}' {
			depth--
		} else if c == '\'' || c == '"' {
			j = skipQuoted(src, j)
			continue
		} else if c == '`' {
			j = skipTemplate(src, j)
			continue
		}
		j++
	}
	return j
}

func isRegexStart(src []byte, pos int) bool {
	j := pos - 1
	for j >= 0 && (src[j] == ' ' || src[j] == '\t' || src[j] == '\r' || src[j] == '\n') {
		j--
	}
	if j < 0 {
		return true
	}
	c := src[j]
	if c == ')' || c == ']' || c == '}' {
		return false
	}
	if isIdentChar(c) || c == '"' || c == '\'' || c == '`' {
		return false
	}
	return true
}

func skipRegex(src []byte, pos int) int {
	n := len(src)
	k := pos + 1
	inClass := false
	for k < n {
		c := src[k]
		if c == '\\' {
			k += 2
			continue
		}
		if c == '\n' {
			return k
		}
		if c == '[' {
			inClass = true
			k++
			continue
		}
		if c == ']' {
			inClass = false
			k++
			continue
		}
		if c == '/' && !inClass {
			k++
			for k < n && isIdentChar(src[k]) {
				k++
			}
			return k
		}
		k++
	}
	return n
}

func isIdentStart(c byte) bool {
	return c == '_' || c == '$' || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
}

func isIdentChar(c byte) bool {
	return isIdentStart(c) || (c >= '0' && c <= '9')
}

func IncompleteJS(src []byte) bool {
	n := len(src)
	var stack []byte
	i := 0
	for i < n {
		c := src[i]
		if len(stack) > 0 && stack[len(stack)-1] == '`' {
			switch {
			case c == '\\':
				i += 2
			case c == '`':
				stack = stack[:len(stack)-1]
				i++
			case c == '$' && i+1 < n && src[i+1] == '{':
				stack = append(stack, '}')
				i += 2
			default:
				i++
			}
			continue
		}
		switch {
		case c == '/' && i+1 < n && src[i+1] == '/':
			for i < n && src[i] != '\n' {
				i++
			}
		case c == '/' && i+1 < n && src[i+1] == '*':
			end := bytes.Index(src[i+2:], []byte("*/"))
			if end < 0 {
				return true
			}
			i += end + 4
		case c == '\'' || c == '"':
			i = skipQuoted(src, i)
		case c == '/' && isRegexStart(src, i):
			i = skipRegex(src, i)
		case c == '`':
			stack = append(stack, '`')
			i++
		case c == '(':
			stack = append(stack, ')')
			i++
		case c == '[':
			stack = append(stack, ']')
			i++
		case c == '{':
			stack = append(stack, '}')
			i++
		case len(stack) > 0 && c == stack[len(stack)-1]:
			stack = stack[:len(stack)-1]
			i++
		default:
			i++
		}
	}
	return len(stack) > 0
}

func isPrecededByDot(src []byte, pos int) bool {
	j := pos - 1
	for j >= 0 && (src[j] == ' ' || src[j] == '\t' || src[j] == '\r' || src[j] == '\n') {
		j--
	}
	return j >= 0 && src[j] == '.'
}
