package rust

import (
	"bytes"
	"fmt"
	"path"
	"regexp"
	"slices"
	"strings"
)

type ModuleDecl struct {
	Name              string
	Path              string
	Parent            string
	ParentFromFileDir bool
	Inline            bool
	CfgTest           bool
	DeclCfgTest       bool
	Scope             string
}

type UseDecl struct {
	Path    string
	Glob    bool
	CfgTest bool
	Scope   string
}

type ExternCrate struct {
	Name    string
	As      string
	CfgTest bool
	Scope   string
}

type LocalName struct {
	Name  string
	Scope string
}

type FileFacts struct {
	Binaries            binaryUse
	Modules             []ModuleDecl
	Uses                []UseDecl
	Externs             []ExternCrate
	Locals              []LocalName
	Macros              []string
	PathRefs            []UseDecl
	MacroRefs           []string
	Includes            []IncludeRef
	IncludesManifestDir bool
	KeepsManifestDir    bool
	HasTests            bool
	HasExpansion        bool
	InnerCfgTest        bool
	Gated               bool
	TestFeature         bool
	CfgTest             bool
	TestOnly            bool
	Parent              string
	ParentScope         string
}

type AmbiguousError struct {
	What               string
	Attr               string
	Path               string
	Line, Col          int
	StartByte, EndByte int
}

func (e *AmbiguousError) Error() string {
	if e.Path != "" {
		return fmt.Sprintf("rust: %s:%d:%d: ambiguous test context on %s: %s is not exactly #[cfg(test)]; disambiguate with #[cfg(test)] or move the item", e.Path, e.Line, e.Col, e.What, e.Attr)
	}
	return fmt.Sprintf("rust: ambiguous test context on %s: %s is not exactly #[cfg(test)]; disambiguate with #[cfg(test)] or move the item", e.What, e.Attr)
}

func ParseFacts(path string, content []byte) (*FileFacts, error) {
	tree, err := parseSyntax(content)
	if err != nil {
		return nil, fmt.Errorf("rust: %s: %v", path, err)
	}
	defer tree.release()
	w := &walker{path: path, tree: tree}
	if checkErr := w.checkSyntax(); checkErr != nil {
		return nil, checkErr
	}
	facts := &FileFacts{Binaries: binariesUsed(content)}
	if itemsErr := w.items(tree.root, false, false, facts); itemsErr != nil {
		return nil, itemsErr
	}
	return facts, nil
}

type binaryUse struct {
	names       []string
	computed    bool
	packageName bool
}

func (u *binaryUse) add(other binaryUse) {
	u.names = append(u.names, other.names...)
	u.computed = u.computed || other.computed
	u.packageName = u.packageName || other.packageName
}

var (
	binaryVariable = regexp.MustCompile(`"CARGO_BIN_EXE_([^"{]*)(["{])`)
	binaryCall     = regexp.MustCompile(`(\bfn\s+)?\bcargo_bin(?:_cmd|_str)?(!?)\s*\(\s*(?:"([^"]+)"|(\))|[^"\s)])`)
)

func binariesUsed(content []byte) binaryUse {
	var use binaryUse
	if !bytes.Contains(content, []byte("CARGO_BIN_EXE_")) && !bytes.Contains(content, []byte("cargo_bin")) {
		return use
	}
	name := func(found []byte, computed bool) {
		if computed {
			use.computed = true
			return
		}
		use.names = append(use.names, string(found))
	}
	for _, match := range binaryVariable.FindAllSubmatch(content, -1) {
		name(match[1], len(match[1]) == 0 || string(match[2]) == "{")
	}
	for _, match := range binaryCall.FindAllSubmatch(content, -1) {
		switch {
		case len(match[1]) > 0:
		case len(match[4]) == 0:
			name(match[3], len(match[3]) == 0)
		case len(match[2]) > 0:
			use.packageName = true
		}
	}
	return use
}

type walker struct {
	path string
	tree *syntaxTree
}

func (w *walker) checkSyntax() error {
	e, ancestors, ok := w.tree.root.findError(nil, tolerateError)
	if !ok {
		return nil
	}
	line, col := e.position()
	return fmt.Errorf("rust: %s:%d:%d: %s", w.path, line, col, w.describe(e, ancestors))
}

func tolerateError(e syntaxNode, ancestors []syntaxNode) bool {
	region, tolerated := e.unclosedItemTail()
	if !tolerated {
		if keywordOf(e) != "" {
			return false
		}
		region = []syntaxNode{e}
	}
	for _, a := range slices.Backward(ancestors) {
		switch a.kind() {
		case "mod_item", "use_declaration", "extern_crate_declaration":
			return false
		case "foreign_mod_item":
			tolerated = tolerated || a.field("body").valid()
		case "block", "impl_item", "trait_item", "struct_item", "union_item", "enum_item":
			tolerated = true
		}
	}
	if !tolerated {
		return false
	}
	for _, r := range region {
		if isDeclKeyword(r.kind()) || r.containsDecl() {
			return false
		}
	}
	return true
}

func keywordOf(e syntaxNode) string {
	if e.n.IsMissing() {
		return ""
	}
	switch tok := e.firstToken(); tok {
	case "mod", "use", "extern":
		return tok
	}
	return ""
}

func (w *walker) describe(e syntaxNode, ancestors []syntaxNode) string {
	kw := keywordOf(e)
	for i := len(ancestors) - 1; kw == "" && i >= 0; i-- {
		switch ancestors[i].kind() {
		case "mod_item":
			kw = "mod"
		case "use_declaration":
			kw = "use"
		case "extern_crate_declaration":
			kw = "extern"
		}
	}
	switch kw {
	case "mod":
		if !w.modHasName(e, ancestors) {
			return "expected module name after `mod`"
		}
		return "expected `;` or `{` after `mod` declaration"
	case "use":
		return "malformed or unterminated `use` declaration"
	case "extern":
		return "malformed `extern crate` declaration"
	}
	if e.n.IsMissing() {
		return fmt.Sprintf("syntax error: missing %s", e.kind())
	}
	return fmt.Sprintf("syntax error near %q", w.snippet(e))
}

func (w *walker) modHasName(e syntaxNode, ancestors []syntaxNode) bool {
	node := e
	if !e.n.IsMissing() && e.kind() == "ERROR" {
		toks := e.tokens()
		return len(toks) > 1 && isIdentWord(toks[1])
	}
	for _, a := range slices.Backward(ancestors) {
		if a.kind() == "mod_item" {
			node = a
			break
		}
	}
	return node.field("name").valid()
}

func isIdentWord(s string) bool {
	if s == "" {
		return false
	}
	c := s[0]
	return c == '_' || c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= 0x80
}

func (w *walker) snippet(e syntaxNode) string {
	text := e.text()
	if i := strings.IndexByte(text, '\n'); i >= 0 {
		text = text[:i]
	}
	if len(text) > 40 {
		text = text[:40]
	}
	return text
}

func (w *walker) items(parent syntaxNode, testScope, inFn bool, facts *FileFacts) error {
	var attrs []syntaxNode
	for _, child := range parent.children() {
		switch child.kind() {
		case "attribute_item":
			attrs = append(attrs, child)
			continue
		case "line_comment", "block_comment":
			continue
		case "inner_attribute_item":
			if !inFn && parent.n == w.tree.root.n && isCfgTestAttr(child.attribute()) {
				facts.InnerCfgTest = true
			}
			if !inFn && parent.n == w.tree.root.n && canCompileOut(child.attribute()) {
				facts.Gated = true
			}
			if parent.n == w.tree.root.n && enablesTestCrate(child.attribute()) {
				facts.TestFeature = true
			}
			w.attributeIncludes(child.attribute(), testScope, facts)
			continue
		}
		itemTest := testScope || slices.ContainsFunc(attrs, func(a syntaxNode) bool {
			return isTestAttr(a.attribute()) || isCfgTestAttr(a.attribute())
		})
		if !inFn && (isItemMacro(parent, child) || slices.ContainsFunc(attrs, func(a syntaxNode) bool { return expandsItem(a.attribute()) })) {
			facts.HasExpansion = true
			facts.HasTests = facts.HasTests || itemTest
		}
		for _, a := range attrs {
			w.attributeRefs(a.attribute(), itemTest, facts)
			w.attributeIncludes(a.attribute(), itemTest, facts)
		}
		if wasmFuturesExpansion(attrs, child) {
			facts.PathRefs = append(facts.PathRefs, UseDecl{Path: "wasm_bindgen_futures", CfgTest: itemTest})
		}
		switch child.kind() {
		case "token_tree":
		case "macro_definition":
			var body FileFacts
			w.tokenPathRefs(child, itemTest, &body)
			for _, ref := range body.PathRefs {
				facts.MacroRefs = append(facts.MacroRefs, ref.Path)
			}
			if name := child.field("name"); name.valid() {
				facts.Macros = append(facts.Macros, name.text())
			}
		case "macro_invocation":
			if m := child.field("macro"); isScopedPath(m) {
				w.pathRef(m, itemTest, facts)
			}
			if !quotesCode(child) {
				w.macroIncludes(child, itemTest, facts)
			}
			for _, c := range child.children() {
				if c.kind() != "token_tree" {
					continue
				}
				if !quotesCode(child) {
					w.tokenPathRefs(c, itemTest, facts)
				}
				if !inFn && !includeMacros[macroName(child)] {
					if err := w.tokenItems(c, itemTest, facts); err != nil {
						return err
					}
				}
			}
		case "mod_item":
			if err := w.mod(child, attrs, testScope, inFn, facts); err != nil {
				return err
			}
		case "use_declaration":
			cfgTest, err := w.scopeTest("use declaration", attrs, testScope)
			if err != nil {
				return err
			}
			w.use(child, cfgTest, facts)
		case "extern_crate_declaration":
			cfgTest, err := w.scopeTest("extern crate declaration", attrs, testScope)
			if err != nil {
				return err
			}
			w.extern(child, cfgTest, facts)
		case "function_item", "function_signature_item":
			if err := w.function(child, attrs, testScope, inFn, facts); err != nil {
				return err
			}
		case "enum_item":
			if name := child.field("name"); name.valid() {
				facts.Locals = append(facts.Locals, LocalName{Name: name.text()})
			}
			if err := w.items(child, itemTest, inFn, facts); err != nil {
				return err
			}
		case "scoped_identifier", "scoped_type_identifier":
			if p := parent.field("path"); !isScopedPath(parent) || !p.valid() || p.start() != child.start() {
				w.pathRef(child, testScope, facts)
			}
			if err := w.items(child, testScope, inFn, facts); err != nil {
				return err
			}
		default:
			if err := w.items(child, itemTest, inFn, facts); err != nil {
				return err
			}
		}
		attrs = attrs[:0]
	}
	return nil
}

func (w *walker) tokenItems(tt syntaxNode, testScope bool, facts *FileFacts) error {
	lo, hi := tt.start()+1, tt.end()-1
	if hi > lo {
		sub, err := parseRange(w.tree.src, lo, hi)
		if err == nil {
			defer sub.release()
			if !sub.root.n.HasErrorOrMissing() {
				sw := &walker{path: w.path, tree: sub}
				return sw.items(sub.root, testScope, false, facts)
			}
		}
	}
	kids := tt.children()
	for i, c := range kids {
		if c.kind() == "token_tree" && !includeMacros[macroNameBefore(kids, i)] {
			if err := w.tokenItems(c, testScope, facts); err != nil {
				return err
			}
		}
	}
	return nil
}

func wasmFuturesExpansion(attrs []syntaxNode, item syntaxNode) bool {
	exported := slices.ContainsFunc(attrs, func(a syntaxNode) bool {
		parts := a.attribute().children()
		if len(parts) == 0 {
			return false
		}
		name := parts[0].text()
		return name == "wasm_bindgen" || strings.HasSuffix(name, "::wasm_bindgen")
	})
	if !exported {
		return false
	}
	leaves := item.leaves()
	for i := 1; i < len(leaves); i++ {
		if leaves[i-1].text() == "async" && leaves[i].text() == "fn" {
			return true
		}
	}
	return false
}

func quotesCode(call syntaxNode) bool {
	name := call.field("macro").text()
	if i := strings.LastIndex(name, "::"); i >= 0 {
		name = name[i+2:]
	}
	return name == "quote" || name == "quote_spanned"
}

func (w *walker) tokenPathRefs(tt syntaxNode, cfgTest bool, facts *FileFacts) {
	leaves := tt.leaves()
	for i, l := range leaves {
		if l.kind() != "identifier" || i+1 >= len(leaves) || leaves[i+1].text() != "::" {
			continue
		}
		if i > 0 && (leaves[i-1].text() == "$" || leaves[i-1].text() == "::" && i > 1 && endsPath(leaves[i-2])) {
			continue
		}
		facts.PathRefs = append(facts.PathRefs, UseDecl{Path: l.text(), CfgTest: cfgTest})
	}
}

func endsPath(n syntaxNode) bool {
	switch n.kind() {
	case "identifier", "type_identifier", "primitive_type", "metavariable", "self", "super", "crate":
		return true
	}
	return n.text() == ">"
}

func (w *walker) attributeRefs(attr syntaxNode, cfgTest bool, facts *FileFacts) {
	for _, c := range attr.children() {
		switch c.kind() {
		case "scoped_identifier":
			w.pathRef(c, cfgTest, facts)
		case "token_tree":
			w.tokenPathRefs(c, cfgTest, facts)
			w.stringPathRefs(c, cfgTest, facts)
		}
	}
}

var pathValuedKeys = map[string]bool{"with": true, "serialize_with": true, "deserialize_with": true, "default": true}

func (w *walker) stringPathRefs(tt syntaxNode, cfgTest bool, facts *FileFacts) {
	kids := tt.children()
	for i, c := range kids {
		if c.kind() == "token_tree" {
			w.stringPathRefs(c, cfgTest, facts)
			continue
		}
		if c.kind() != "string_literal" || i < 2 || kids[i-1].text() != "=" || !pathValuedKeys[kids[i-2].text()] {
			continue
		}
		value := stringLiteralValue(c)
		head, _, scoped := strings.Cut(value, "::")
		if !rustPath.MatchString(value) || !scoped && kids[i-2].text() != "with" {
			continue
		}
		facts.PathRefs = append(facts.PathRefs, UseDecl{Path: head, CfgTest: cfgTest})
	}
}

var rustPath = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_]*(::[A-Za-z_][A-Za-z0-9_]*)*$`)

func (w *walker) scopeTest(what string, attrs []syntaxNode, testScope bool) (bool, error) {
	if testScope {
		return true, nil
	}
	cfgTest := false
	for _, a := range attrs {
		test, err := w.gatesTest(what, a)
		if err != nil {
			return false, err
		}
		cfgTest = cfgTest || test
	}
	return cfgTest, nil
}

func (w *walker) function(fn syntaxNode, attrs []syntaxNode, testScope, inFn bool, facts *FileFacts) error {
	isTest, err := w.scopeTest("function", attrs, testScope)
	if err != nil {
		return err
	}
	for _, field := range []string{"type_parameters", "parameters", "return_type", "body"} {
		if n := fn.field(field); n.valid() {
			if itemsErr := w.items(n, isTest, true, facts); itemsErr != nil {
				return itemsErr
			}
		}
	}
	for _, c := range fn.children() {
		if c.kind() != "where_clause" {
			continue
		}
		if itemsErr := w.items(c, isTest, true, facts); itemsErr != nil {
			return itemsErr
		}
	}
	if !inFn && slices.ContainsFunc(attrs, func(a syntaxNode) bool {
		return isTestAttr(a.attribute()) || isTestMacro(a.attribute())
	}) {
		facts.HasTests = true
	}
	return nil
}

func (w *walker) mod(m syntaxNode, attrs []syntaxNode, testScope, inFn bool, facts *FileFacts) error {
	name := m.field("name").text()
	cfgTest, err := w.scopeTest("module "+name, attrs, testScope)
	if err != nil {
		return err
	}
	pathOverride := ""
	for _, a := range attrs {
		if v, ok := pathAttr(a.attribute()); ok {
			pathOverride = v
		}
	}
	body := m.field("body")
	if !body.valid() {
		facts.Modules = append(facts.Modules, ModuleDecl{Name: name, Path: pathOverride, CfgTest: cfgTest, DeclCfgTest: cfgTest})
		return nil
	}
	cfgTest = cfgTest || slices.ContainsFunc(body.children(), func(c syntaxNode) bool {
		return c.kind() == "inner_attribute_item" && isCfgTestAttr(c.attribute())
	})
	facts.Modules = append(facts.Modules, ModuleDecl{Name: name, Inline: true, CfgTest: cfgTest, DeclCfgTest: cfgTest})
	sub := &FileFacts{}
	if itemsErr := w.items(body, cfgTest, inFn, sub); itemsErr != nil {
		return itemsErr
	}
	seg := moduleFileName(name)
	if pathOverride != "" {
		seg = pathOverride
	}
	for i := range sub.Modules {
		mod := &sub.Modules[i]
		if !strings.HasPrefix(mod.Parent, "/") {
			mod.Parent = path.Join(seg, mod.Parent)
		}
		mod.ParentFromFileDir = pathOverride != ""
		mod.Scope = path.Join(name, mod.Scope)
	}
	for i := range sub.Uses {
		sub.Uses[i].Scope = path.Join(name, sub.Uses[i].Scope)
	}
	for i := range sub.Externs {
		sub.Externs[i].Scope = path.Join(name, sub.Externs[i].Scope)
	}
	for i := range sub.Locals {
		sub.Locals[i].Scope = path.Join(name, sub.Locals[i].Scope)
	}
	for i := range sub.PathRefs {
		sub.PathRefs[i].Scope = path.Join(name, sub.PathRefs[i].Scope)
	}
	facts.Modules = append(facts.Modules, sub.Modules...)
	facts.Uses = append(facts.Uses, sub.Uses...)
	facts.Externs = append(facts.Externs, sub.Externs...)
	facts.Locals = append(facts.Locals, sub.Locals...)
	facts.Macros = append(facts.Macros, sub.Macros...)
	facts.PathRefs = append(facts.PathRefs, sub.PathRefs...)
	facts.MacroRefs = append(facts.MacroRefs, sub.MacroRefs...)
	facts.Includes = append(facts.Includes, sub.Includes...)
	facts.IncludesManifestDir = facts.IncludesManifestDir || sub.IncludesManifestDir
	facts.KeepsManifestDir = facts.KeepsManifestDir || sub.KeepsManifestDir
	facts.HasTests = facts.HasTests || sub.HasTests
	facts.HasExpansion = facts.HasExpansion || sub.HasExpansion
	return nil
}

func (w *walker) use(u syntaxNode, cfgTest bool, facts *FileFacts) {
	arg := u.field("argument")
	for _, p := range w.expandUse(arg, "", facts) {
		facts.Uses = append(facts.Uses, UseDecl{Path: p, Glob: strings.HasSuffix(p, "::*"), CfgTest: cfgTest})
	}
}

func isScopedPath(n syntaxNode) bool {
	k := n.kind()
	return k == "scoped_identifier" || k == "scoped_type_identifier"
}

func (w *walker) pathRef(n syntaxNode, cfgTest bool, facts *FileFacts) {
	for {
		p := n.field("path")
		if !p.valid() {
			n = n.field("name")
			break
		}
		n = p
		if !isScopedPath(p) {
			break
		}
	}
	if !n.valid() || n.kind() != "identifier" {
		return
	}
	facts.PathRefs = append(facts.PathRefs, UseDecl{Path: n.text(), CfgTest: cfgTest})
}

func joinUse(prefix, rest string) string {
	if prefix == "" {
		return rest
	}
	if rest == "" {
		return prefix
	}
	return prefix + "::" + rest
}

func (w *walker) expandUse(n syntaxNode, prefix string, facts *FileFacts) []string {
	if !n.valid() {
		return nil
	}
	switch n.kind() {
	case "use_as_clause":
		if alias := n.field("alias"); alias.valid() {
			facts.Locals = append(facts.Locals, LocalName{Name: alias.text()})
		}
		return w.expandUse(n.field("path"), prefix, facts)
	case "scoped_use_list":
		inner := prefix
		if p := n.field("path"); p.valid() {
			inner = joinUse(prefix, p.joined())
		}
		return w.expandUse(n.field("list"), inner, facts)
	case "use_list":
		var out []string
		for _, c := range n.children() {
			if !c.isNamed() || c.isExtra() {
				continue
			}
			out = append(out, w.expandUse(c, prefix, facts)...)
		}
		return out
	case "self":
		if prefix == "" {
			return nil
		}
		return []string{prefix}
	}
	return []string{joinUse(prefix, n.joined())}
}

func (w *walker) extern(e syntaxNode, cfgTest bool, facts *FileFacts) {
	ex := ExternCrate{Name: e.field("name").text(), CfgTest: cfgTest}
	if alias := e.field("alias"); alias.valid() {
		ex.As = alias.text()
	}
	facts.Externs = append(facts.Externs, ex)
}

func (w *walker) gatesTest(what string, item syntaxNode) (bool, error) {
	attr := item.attribute()
	if !attr.valid() {
		return false, nil
	}
	if isTestAttr(attr) || isTestMacro(attr) || isCfgTestAttr(attr) {
		return true, nil
	}
	if !isCfgAttr(attr) && mentionsTest(attr) {
		line, col := item.position()
		return false, &AmbiguousError{
			What: what, Attr: "#[" + strings.TrimSpace(attr.text()) + "]",
			Path: w.path, Line: line, Col: col,
			StartByte: item.start(), EndByte: item.end(),
		}
	}
	return false, nil
}

func isItemMacro(parent, child syntaxNode) bool {
	if child.kind() != "macro_invocation" {
		return false
	}
	switch parent.kind() {
	case "source_file", "declaration_list", "expression_statement":
		return true
	}
	return false
}

var inertAttrs = setOf([]string{
	"allow", "automatically_derived", "cfg", "cold", "default", "deny", "deprecated", "doc", "expect", "export_name", "forbid",
	"global_allocator", "ignore", "inline", "link", "link_name", "link_section", "macro_export", "macro_use", "must_use", "no_mangle",
	"non_exhaustive", "panic_handler", "path", "proc_macro", "proc_macro_attribute", "proc_macro_derive", "repr", "should_panic",
	"target_feature", "test", "track_caller", "unsafe", "used", "warn",
})

var toolAttrs = setOf([]string{"clippy", "diagnostic", "miri", "rust_analyzer", "rustfmt"})

var inertDerives = setOf([]string{"Clone", "Copy", "Debug", "Default", "Eq", "Hash", "Ord", "PartialEq", "PartialOrd", "(", ")", ","})

func expandsItem(attr syntaxNode) bool {
	if !attr.valid() {
		return false
	}
	toks := attr.tokens()
	switch {
	case len(toks) == 0:
		return false
	case toks[0] == "derive":
		return slices.ContainsFunc(toks[1:], func(tok string) bool { return !inertDerives[tok] })
	case len(toks) > 1 && toks[1] == "::":
		return !toolAttrs[toks[0]]
	}
	return !inertAttrs[toks[0]]
}

func isTestAttr(attr syntaxNode) bool {
	if !attr.valid() {
		return false
	}
	toks := attr.tokens()
	return len(toks) == 1 && toks[0] == "test"
}

func isTestMacro(attr syntaxNode) bool {
	kids := attr.children()
	return len(kids) > 0 && isScopedPath(kids[0]) && kids[0].field("name").text() == "test"
}

// enablesTestCrate reports #![feature(test)], which gives the crate the compiler's own test crate.
func enablesTestCrate(attr syntaxNode) bool {
	return attr.valid() && attr.firstToken() == "feature" && slices.Contains(attr.tokens()[1:], testCrate)
}

func isCfgAttr(attr syntaxNode) bool {
	return attr.valid() && attr.firstToken() == "cfg"
}

func isCfgTestAttr(attr syntaxNode) bool {
	if !isCfgAttr(attr) {
		return false
	}
	kids := attr.children()
	args := kids[len(kids)-1]
	without, with := cfgPredicates(args, false), cfgPredicates(args, true)
	return len(with) == 1 && !without[0].canHold && with[0].canHold
}

func canCompileOut(attr syntaxNode) bool {
	if !isCfgAttr(attr) {
		return false
	}
	kids := attr.children()
	with := cfgPredicates(kids[len(kids)-1], true)
	return len(with) == 1 && with[0].canFail
}

type cfgOutcome struct{ canHold, canFail bool }

func cfgPredicates(args syntaxNode, test bool) []cfgOutcome {
	var out []cfgOutcome
	var predicate []syntaxNode
	flush := func() {
		if len(predicate) > 0 {
			out = append(out, cfgPredicate(predicate, test))
		}
		predicate = nil
	}
	for _, c := range args.children() {
		switch {
		case c.isExtra():
		case c.kind() == "(" || c.kind() == ")" || c.kind() == ",":
			flush()
		default:
			predicate = append(predicate, c)
		}
	}
	flush()
	return out
}

func cfgPredicate(predicate []syntaxNode, test bool) cfgOutcome {
	unknown := cfgOutcome{canHold: true, canFail: true}
	name := predicate[0].text()
	if len(predicate) == 1 {
		if name == "test" {
			return cfgOutcome{canHold: test, canFail: !test}
		}
		return unknown
	}
	if len(predicate) != 2 || predicate[1].kind() != "token_tree" {
		return unknown
	}
	operands := cfgPredicates(predicate[1], test)
	canHold := func(o cfgOutcome) bool { return o.canHold }
	canFail := func(o cfgOutcome) bool { return o.canFail }
	cannotHold := func(o cfgOutcome) bool { return !o.canHold }
	cannotFail := func(o cfgOutcome) bool { return !o.canFail }
	switch {
	case name == "all":
		return cfgOutcome{canHold: !slices.ContainsFunc(operands, cannotHold), canFail: slices.ContainsFunc(operands, canFail)}
	case name == "any":
		return cfgOutcome{canHold: slices.ContainsFunc(operands, canHold), canFail: !slices.ContainsFunc(operands, cannotFail)}
	case name == "not" && len(operands) == 1:
		return cfgOutcome{canHold: operands[0].canFail, canFail: operands[0].canHold}
	}
	return unknown
}

func mentionsTest(attr syntaxNode) bool {
	for _, leaf := range attr.leaves() {
		if leaf.kind() == "identifier" && leaf.text() == "test" {
			return true
		}
	}
	return false
}

func pathAttr(attr syntaxNode) (string, bool) {
	if !attr.valid() {
		return "", false
	}
	kids := attr.children()
	if len(kids) != 3 || kids[0].text() != "path" || kids[1].text() != "=" || kids[2].kind() != "string_literal" {
		return "", false
	}
	return stringLiteralValue(kids[2]), true
}

func stringLiteralValue(lit syntaxNode) string {
	var b strings.Builder
	for _, c := range lit.children() {
		switch c.kind() {
		case "string_content":
			b.WriteString(c.text())
		case "escape_sequence":
			b.WriteString(c.text()[1:])
		}
	}
	return b.String()
}

func (n syntaxNode) attribute() syntaxNode {
	for _, c := range n.children() {
		if c.kind() == "attribute" {
			return c
		}
	}
	return syntaxNode{}
}
