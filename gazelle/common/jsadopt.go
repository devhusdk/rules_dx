package common

import (
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
)

var jsLoaders = []string{"import", "require", "require.resolve", "import.meta.resolve"}

var jsFolderLoader = regexp.MustCompile(`(?s)\b(require|import\.meta)\b.*\.(context|webpackContext|glob|globEager)$`)

func InSiblingLibrary(args language.GenerateArgs, owners *Owners, r *rule.Rule, attr, libraryKind string) func(file string) bool {
	var siblings []string
	for _, dep := range ExprSources(args.File, r.Attr(attr)) {
		if name, sibling := SiblingName(args.Config, args.Rel, dep); sibling {
			siblings = append(siblings, name)
		}
	}
	return func(file string) bool {
		holders, _ := owners.Names(file, libraryKind)
		return slices.ContainsFunc(holders, func(name string) bool { return slices.Contains(siblings, name) })
	}
}

func (n JSNaming) ReadWritten(args language.GenerateArgs, files []SourceFile, compiled func(file string, refs []ImportRef) []ImportRef) SourceImports {
	var out SourceImports
	var refs []ImportRef
	own := make(map[string]bool)
	for _, file := range files {
		name := path.Join(args.Rel, file.Name)
		own[name] = true
		if !HasExt(file.Name, n.Exts) {
			out.Partial = true
			continue
		}
		module := ModuleIdentity(args.Rel, n.ModuleName(file.Name))
		own[module] = true
		out.Mentioned = append(out.Mentioned, ModuleNames(module)...)
		found := ParseSourceImportRefs(args.Config, file.Name, file.Content, path.Dir(name))
		for _, ref := range found {
			out.Mentioned = append(out.Mentioned, ModuleNames(ref.Root)...)
		}
		mentioned, open := mentionedPaths(args.Config, path.Dir(name), string(file.Content))
		out.Mentioned = append(out.Mentioned, mentioned...)
		out.Partial = out.Partial || open || loadsComputed(file.Content)
		helpers, err := importedHelpers(args.Config, path.Dir(name), file.Name)
		out.Partial = out.Partial || err != nil
		replaced, err := browserReplacements(args.Config, path.Dir(name), file.Name)
		out.Partial = out.Partial || err != nil
		refs = slices.Concat(refs, compiled(file.Name, found), helpers, replaced)
	}
	out.Imports = WrapRefImportSet(n.resolvable(args.Config, slices.DeleteFunc(refs, func(ref ImportRef) bool {
		return ref.Relative && slices.ContainsFunc(ModuleNames(ref.Root), func(name string) bool { return own[name] })
	})))
	return out
}

func mentionedPaths(c *config.Config, dir, text string) (names []string, open bool) {
	mention := func(file string) { names = append(names, ModuleNames(aliasRef(file, JSModuleExts).root)...) }
	for _, quoted := range strings.FieldsFunc(text, func(r rune) bool { return strings.ContainsRune("\"'`\n", r) }) {
		for _, word := range append(strings.FieldsFunc(quoted, func(r rune) bool { return strings.ContainsRune(" \t\r(){}<>[],;=|", r) }), quoted) {
			if !strings.HasPrefix(word, "./") && !strings.HasPrefix(word, "../") && word != "." && word != ".." {
				continue
			}
			open = open || strings.HasSuffix(word, "/") || strings.HasSuffix(word, "$") || strings.Contains(word, "*")
			if end := strings.IndexAny(word, "?#"); end >= 0 {
				word = word[:end]
			}
			mention(path.Join(dir, word))
		}
		if strings.ContainsAny(quoted, " \t") {
			continue
		}
		if path.Ext(quoted) != "" {
			mention(path.Join(dir, quoted))
		}
		for _, file := range tsPathsFor(c).Candidates(quoted) {
			mention(file)
		}
	}
	return names, open
}

func loadsComputed(src []byte) bool {
	tree, lang := parseJS(src)
	defer tree.Release()
	computed := false
	if tree.Root == nil {
		return false
	}
	treesitter.Walk(tree.Root, func(n *treesitter.Node) bool {
		callee := "function"
		switch n.Type(lang) {
		case "string", "template_string":
			text := treesitter.Text(n, src)
			computed = computed || strings.Contains(text, "*") && strings.Contains(text, "/") && !strings.ContainsAny(text, " \t\n")
			return !computed
		case "call_expression":
		case "new_expression":
			callee = "constructor"
		default:
			return !computed
		}
		fn, args := n.ChildByFieldName(callee, lang), n.ChildByFieldName("arguments", lang)
		if fn == nil || args == nil {
			return !computed
		}
		name := treesitter.Text(fn, src)
		computed = computed || jsFolderLoader.MatchString(name)
		if slices.Contains(jsLoaders, name) || name == "URL" && strings.Contains(treesitter.Text(args, src), moduleURLBase) {
			first := firstNamed(args, lang)
			computed = computed || first != nil && !literalText(first, lang)
		}
		return !computed
	})
	return computed
}

func literalText(n *treesitter.Node, lang *ts.Language) bool {
	switch n.Type(lang) {
	case "string":
		return true
	case "template_string":
		for i := range n.NamedChildCount() {
			if n.NamedChild(i).Type(lang) == "template_substitution" {
				return false
			}
		}
		return true
	}
	return false
}
