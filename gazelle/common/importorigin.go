package common

import (
	"regexp"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

const definitionSuffix = "#definition"

type ImportOrigin struct {
	Packages []string
	Rooted   bool
	Through  string
}

func MergeOrigins(origins []ImportOrigin, more ...ImportOrigin) []ImportOrigin {
	for _, origin := range more {
		if !slices.ContainsFunc(origins, func(o ImportOrigin) bool {
			return o.Rooted == origin.Rooted && o.Through == origin.Through && slices.Equal(o.Packages, origin.Packages)
		}) {
			origins = append(origins, origin)
		}
	}
	return origins
}

type failedImport struct {
	name      string
	module    string
	hint      string
	providers string
	unread    bool
}

func explained(c *config.Config, ix *resolve.RuleIndex, spec ResolveSpec, name string, failed map[string]bool) bool {
	origins := spec.Origins[name]
	return len(origins) > 0 && !slices.ContainsFunc(origins, func(origin ImportOrigin) bool {
		return origin.Through == "" || !failed[origin.Through] && !insideDefinition(c, ix, spec.LanguageName, origin)
	})
}

func insideDefinition(c *config.Config, ix *resolve.RuleIndex, lang string, origin ImportOrigin) bool {
	for name := origin.Through; name != ""; name = name[:max(strings.LastIndexByte(name, '.'), 0)] {
		if isJVMClass(name) || slices.ContainsFunc(append([]string{""}, origin.Packages...), func(pkg string) bool {
			imp := resolve.ImportSpec{Lang: lang, Imp: JoinDot(pkg, name) + definitionSuffix}
			return len(ix.FindRulesByImportWithConfig(c, imp, lang)) > 0
		}) {
			return true
		}
	}
	return false
}

type Unqualified struct {
	Packages []string
	Names    []string
}

func UnqualifiedNames(packages, names, imports []string) []Unqualified {
	imported := make(map[string]bool, len(imports))
	for _, name := range imports {
		imported[name[strings.LastIndexByte(name, '.')+1:]] = true
	}
	names = slices.DeleteFunc(names, func(name string) bool { return imported[name] })
	if len(packages) == 0 || len(names) == 0 {
		return nil
	}
	return []Unqualified{{Packages: packages, Names: names}}
}

var qualifiedClassRe = regexp.MustCompile(`^[a-z_][\w$]*(?:\.[a-z_][\w$]*)*\.[A-Z][\w$]*$`)

var qualifiedTemplateRe = regexp.MustCompile(`^(?:[a-z_]\w*\.)+(?:` + strings.Join(TwirlFormats, "|") + `)(?:\.[A-Za-z_][\w$]*)+$`)

func (p *ParsedSource) AddQualifiedClasses(tree *treesitter.Tree, kinds ...string) {
	p.addQualifiedUnder(tree, tree.Root, kinds)
}

func (p *ParsedSource) addQualifiedUnder(tree *treesitter.Tree, root *treesitter.Node, kinds []string) {
	tree.Walk(root, func(n *treesitter.Node) bool {
		kind := tree.Type(n)
		if strings.HasPrefix(kind, "import_") {
			return false
		}
		if strings.HasPrefix(kind, "package_") {
			for _, c := range n.Children() {
				if strings.HasSuffix(tree.Type(c), "annotation") {
					p.addQualifiedUnder(tree, c, kinds)
				}
			}
			return false
		}
		if !slices.Contains(kinds, kind) {
			return true
		}
		name, _, _ := strings.Cut(tree.Dotted(n), "<")
		name = strings.TrimPrefix(name, "_root_.")
		p.AddQualified(name)
		return true
	})
}

func (p *ParsedSource) AddQualified(name string) {
	first, _, _ := strings.Cut(name, ".")
	if !qualifiedClassRe.MatchString(name) && !qualifiedTemplateRe.MatchString(name) || first == "this" || first == "super" || slices.Contains(p.Imports, name) {
		return
	}
	if p.Conditional == nil {
		p.Conditional = make(map[string]bool)
	}
	p.Conditional[name] = true
	p.Imports = append(p.Imports, name)
}

func StartsLower(name string) bool {
	first, _ := utf8.DecodeRuneInString(name)
	return !unicode.IsUpper(first)
}

type ImportScope struct {
	Origins     map[string][]ImportOrigin
	Conditional map[string]bool
	Unqualified []Unqualified
}

func (s *ImportScope) merge(parsed ParsedSource, seen func(name string) bool) {
	if s.Origins == nil {
		s.Origins, s.Conditional = make(map[string][]ImportOrigin), make(map[string]bool)
	}
	for name, more := range parsed.Origins {
		s.Origins[name] = MergeOrigins(s.Origins[name], more...)
	}
	for _, name := range parsed.Imports {
		s.Conditional[name] = parsed.Conditional[name] && (s.Conditional[name] || !seen(name))
	}
	s.Unqualified = append(s.Unqualified, parsed.Unqualified...)
}
