package ocaml

import (
	"maps"
	"path"
	"path/filepath"
	"regexp"
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	"github.com/devhusdk/rules_dx/gazelle/ocaml/syntax"
	"github.com/odvcencio/gotreesitter/grammars/cpp"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	stubLibraryKind = "cc_library"
	stubAttr        = "cc_deps"
)

func Externals(content []byte) []string {
	tree := treesitter.Parse(syntax.Grammar(), content)
	defer tree.Release()
	var names []string
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if tree.Type(n) != "external" {
			return true
		}
		for _, c := range n.Children() {
			if tree.Type(c) != "string" {
				continue
			}
			if text := tree.FirstChild(c, "string_content"); text != nil {
				names = append(names, tree.Text(text))
			}
		}
		return false
	})
	return names
}

var runtimeMarkers = regexp.MustCompile(`\bCAML(prim|export)\b`)

func CFunctions(content []byte, cxx bool) []string {
	tree := treesitter.ParsePartial(cpp.Language(), runtimeMarkers.ReplaceAll(content, nil))
	defer tree.Release()
	var names []string
	var visit func(n *treesitter.Node, exported bool)
	visit = func(n *treesitter.Node, exported bool) {
		switch tree.Type(n) {
		case "function_definition":
			if name := definedName(tree, n); exported && name != "" {
				names = append(names, name)
			}
			return
		case "linkage_specification":
			exported = tree.Text(tree.FirstChild(n, "string_literal")) == `"C"`
		}
		for _, c := range n.Children() {
			visit(c, exported)
		}
	}
	if tree.Root != nil {
		visit(tree.Root, !cxx)
	}
	return names
}

func definedName(tree *treesitter.Tree, definition *treesitter.Node) string {
	name := ""
	for _, c := range definition.Children() {
		switch tree.Type(c) {
		case "storage_class_specifier":
			if tree.Text(c) == "static" {
				return ""
			}
		case "function_declarator", "pointer_declarator":
			name = declaredName(tree, c)
		}
	}
	return name
}

func declaredName(tree *treesitter.Tree, declarator *treesitter.Node) string {
	if inner := tree.FirstChild(declarator, "pointer_declarator"); inner != nil {
		return declaredName(tree, inner)
	}
	if inner := tree.FirstChild(declarator, "function_declarator"); inner != nil {
		return declaredName(tree, inner)
	}
	return tree.Text(tree.FirstChild(declarator, "identifier"))
}

type stubLibraries struct {
	rules   map[string]*rule.Rule
	defines map[string][]string
}

func readStubLibraries(args language.GenerateArgs, rep common.Reporter) stubLibraries {
	found := stubLibraries{rules: make(map[string]*rule.Rule), defines: make(map[string][]string)}
	gone := goneLibraries(args)
	sources := make(map[string][]string)
	for _, r := range existingRules(args) {
		if r.Kind() == stubLibraryKind && !slices.Contains(gone, r.Name()) {
			found.rules[r.Name()] = r
			sources[r.Name()] = append(sources[r.Name()], common.LocalSources(args.File, r, "srcs")...)
		}
	}
	for _, library := range slices.Sorted(maps.Keys(sources)) {
		slices.Sort(sources[library])
		for _, src := range slices.Compact(sources[library]) {
			content, err := common.ReadOptional(filepath.Join(args.Dir, filepath.FromSlash(src)))
			if err != nil {
				common.FailRead(rep.Fail, languageName, args.Rel, src, err)
				continue
			}
			for _, name := range CFunctions(content, path.Ext(src) != ".c") {
				if !slices.Contains(found.defines[name], library) {
					found.defines[name] = append(found.defines[name], library)
				}
			}
		}
	}
	return found
}

func goneLibraries(args language.GenerateArgs) []string {
	var gone []string
	for _, r := range args.OtherEmpty {
		if r.Kind() == stubLibraryKind {
			gone = append(gone, r.Name())
		}
	}
	return gone
}

func (s stubLibraries) defining(externals []string) []string {
	var needed []string
	for _, name := range externals {
		if libraries := s.defines[name]; len(libraries) == 1 {
			needed = append(needed, libraries[0])
		}
	}
	slices.Sort(needed)
	return slices.Compact(needed)
}

func linkStubs(args language.GenerateArgs, r *rule.Rule, externals []string, stubs func() stubLibraries) {
	var needed []string
	if len(externals) > 0 {
		libraries := stubs()
		for _, name := range libraries.defining(externals) {
			needed = append(needed, ":"+name)
			common.InheritTestonly(args.File, rule.KindInfo{}, libraries.rules[name], r)
		}
	}
	from := label.New(args.Config.RepoName, args.Rel, r.Name())
	old := common.ExistingRule(args.File, r.Kind(), r.Name())
	if old == nil || old.Attr(stubAttr) == nil {
		if len(needed) > 0 {
			r.SetAttr(stubAttr, needed)
		}
		return
	}
	dropped := make(map[label.Label]bool)
	for _, library := range goneLibraries(args) {
		dropped[common.CanonicalLabel(from, ":"+library)] = true
	}
	written := slices.DeleteFunc(common.ListedStrings(old.Attr(stubAttr)), func(dep string) bool {
		return dropped[common.CanonicalLabel(from, dep)]
	})
	generated := rule.ExprFromValue(common.UnionLabels(from, written, needed))
	r.SetAttr(stubAttr, common.KeepListedExcept(from, args.File, stubAttr, generated, dropped))
}
