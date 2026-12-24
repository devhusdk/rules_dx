package common

import (
	"maps"
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

type IDLSpec struct {
	Name        string
	Kind        string
	Defs        string
	Exts        []string
	StdPrefix   string
	AbsoluteDep bool
	Bindings    []IDLBinding
}

type IDLBinding struct {
	Kind      string
	Infix     string
	Module    string
	Attr      string
	OneSchema bool
}

func IDLBindings(prefix string, rust, oneSchema bool) []IDLBinding {
	bindings := []IDLBinding{
		{prefix + "_cc_library", "_cc", "rules_cc", "deps", false},
		{prefix + "_java_library", "_java", "rules_java", "deps", false},
	}
	if rust {
		bindings = append(bindings, IDLBinding{prefix + "_rust_library", "_rust", "rules_rust", "library", oneSchema})
	}
	return bindings
}

func idlBindingKinds(spec IDLSpec) map[string]rule.KindInfo {
	kinds := map[string]rule.KindInfo{spec.Kind: LibraryKindInfo()}
	for _, b := range spec.Bindings {
		info := rule.KindInfo{
			MatchAttrs:     []string{b.Attr},
			NonEmptyAttrs:  map[string]bool{b.Attr: true},
			MergeableAttrs: map[string]bool{b.Attr: true},
		}
		if b.Attr == "library" {
			info.MergeableAttrs["deps"] = true
			info.ResolveAttrs = map[string]bool{"deps": true}
		}
		kinds[b.Kind] = info
	}
	return kinds
}

func addIDLBindings(spec IDLSpec, args language.GenerateArgs, result language.GenerateResult) language.GenerateResult {
	if len(result.Gen) == 0 && len(result.Empty) == 0 {
		return result
	}
	deps := ModuleDeps(args.Config.RepoRoot)
	var active []IDLBinding
	for _, b := range spec.Bindings {
		if deps[b.Module] {
			active = append(active, b)
		}
	}
	if len(active) == 0 {
		return result
	}
	names := make(map[string]bool)
	for _, lib := range result.Gen {
		names[lib.Name()] = true
	}
	for _, lib := range result.Empty {
		names[lib.Name()] = true
	}
	owned := make(map[string]bool)
	for name := range names {
		for _, b := range active {
			owned[b.Kind+"\x00"+name+b.Infix] = true
		}
	}
	generated := make(map[string]bool)
	for _, lib := range append([]*rule.Rule{}, result.Gen...) {
		if lib.Kind() != spec.Kind {
			continue
		}
		for _, b := range active {
			if b.OneSchema && len(lib.AttrStrings("srcs")) != 1 {
				continue
			}
			r := rule.NewRule(b.Kind, lib.Name()+b.Infix)
			var imports any
			if b.Attr == "library" {
				r.SetAttr("library", ":"+lib.Name())
				imports = boundLibrary{lib}
			} else {
				r.SetAttr("deps", []string{":" + lib.Name()})
			}
			InheritTestonly(args.File, LibraryKindInfo(), lib, r)
			r.SetAttr("visibility", []string{"//visibility:public"})
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, imports)
			generated[b.Kind+"\x00"+r.Name()] = true
		}
	}
	if args.File == nil {
		return result
	}
	entries := NewEntries(args, idlBindingKinds(spec))
	for _, existing := range args.File.Rules {
		key := existing.Kind() + "\x00" + existing.Name()
		if owned[key] && !generated[key] && entries.Unedited(existing) {
			result.Empty = append(result.Empty, rule.NewRule(existing.Kind(), existing.Name()))
		}
	}
	return result
}

type boundLibrary struct{ rule *rule.Rule }

type idlLang struct {
	*SingleLang
	bindings []IDLBinding
}

func (l idlLang) binding(kind string) (IDLBinding, bool) {
	i := slices.IndexFunc(l.bindings, func(b IDLBinding) bool { return b.Kind == kind && b.Attr == "library" })
	if i < 0 {
		return IDLBinding{}, false
	}
	return l.bindings[i], true
}

func (l idlLang) bindingImport(b IDLBinding, from label.Label, library string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: l.Name(), Imp: b.Kind + " " + CanonicalLabel(from, library).String()}
}

func (l idlLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	b, ok := l.binding(r.Kind())
	if !ok || f == nil || r.AttrString("library") == "" {
		return l.SingleLang.Imports(c, r, f)
	}
	return []resolve.ImportSpec{l.bindingImport(b, label.New(c.RepoName, f.Pkg, r.Name()), r.AttrString("library"))}
}

func (l idlLang) Resolve(c *config.Config, ix *resolve.RuleIndex, rc *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	library, ok := raw.(boundLibrary)
	b, bound := l.binding(r.Kind())
	if !ok || !bound {
		l.SingleLang.Resolve(c, ix, rc, r, raw, from)
		return
	}
	defer KeepComputed(r, from)
	var deps []string
	for _, dep := range library.rule.AttrStrings("deps") {
		matches := ix.FindRulesByImportWithConfig(c, l.bindingImport(b, from, dep), l.Name())
		if len(matches) > 1 {
			generated := CanonicalLabel(from, dep).Name + b.Infix
			matches = slices.DeleteFunc(matches, func(m resolve.FindResult) bool { return m.Label.Name != generated })
		}
		for _, m := range matches {
			deps = append(deps, m.Label.Rel(from.Repo, from.Pkg).String())
		}
	}
	if deps = UnionLabels(from, deps); len(deps) > 0 {
		r.SetAttr("deps", KeepSelects(from, deps))
	}
}

const QuotedString = `(?:"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*')`

var (
	slashComments = regexp.MustCompile(QuotedString + `|(?s:/\*.*?\*/)|//[^\n]*`)
	hashComments  = regexp.MustCompile(QuotedString + `|(?s:/\*.*?\*/)|//[^\n]*|#[^\n]*`)
)

func StripIDLComments(content []byte, hash bool) []byte {
	comments := slashComments
	if hash {
		comments = hashComments
	}
	return comments.ReplaceAllFunc(content, func(m []byte) []byte {
		if m[0] == '"' || m[0] == '\'' {
			return m
		}
		return []byte(" ")
	})
}

func ParseIDLStatements(content []byte, statement *regexp.Regexp, hash bool) []string {
	set := make(map[string]bool)
	for _, m := range statement.FindAllSubmatch(StripIDLComments(content, hash), -1) {
		for _, group := range m[1:] {
			if len(group) > 0 {
				set[string(group)] = true
			}
		}
	}
	return slices.Sorted(maps.Keys(set))
}

func NewIDLLanguage(spec IDLSpec, parse func([]byte) []string, hint string) language.Language {
	isSource := func(name string) bool { return HasExt(name, spec.Exts) }
	return idlLang{bindings: spec.Bindings, SingleLang: NewSingleLang(SingleLangSpec{
		LanguageName:   spec.Name,
		LibraryKind:    spec.Kind,
		Kinds:          idlBindingKinds(spec),
		ExtraKinds:     bindingKindNames(spec),
		DefsPackage:    spec.Defs,
		KindDefs:       bindingKindDefs(spec),
		ImportAttr:     "srcs",
		Identity:       func(name string) string { return name },
		PathIdentity:   true,
		IsImportSource: isSource,
		IsStdLib: func(name string) bool {
			return spec.StdPrefix != "" && strings.HasPrefix(name, spec.StdPrefix)
		},
		Lookups: func(pkg, name string) []string {
			if spec.AbsoluteDep && strings.HasPrefix(name, "/") {
				return []string{path.Clean(strings.TrimPrefix(name, "/"))}
			}
			return []string{path.Join(pkg, name), path.Clean(name)}
		},
		UnresolvedHint: hint,
		Generate: func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
			result := GenerateSingleDir(args, map[string]rule.KindInfo{spec.Kind: kinds[spec.Kind]}, SingleDirSpec{
				LanguageName: spec.Name,
				LibraryKind:  spec.Kind,
				IsSource:     isSource,
				IsMainFile:   func(string) bool { return false },
				DirName:      DirTargetName,
				ParseImports: parse,
				MakeRule: func(name string, srcs []string, _ []string) *rule.Rule {
					r := rule.NewRule(spec.Kind, name)
					r.SetAttr("srcs", srcs)
					return r
				},
				Wrap: WrapImportSet,
			}, rep)
			return addIDLBindings(spec, args, result)
		},
	})}
}

func bindingKindNames(spec IDLSpec) []string {
	var kinds []string
	for _, b := range spec.Bindings {
		kinds = append(kinds, b.Kind)
	}
	return kinds
}

func bindingKindDefs(spec IDLSpec) map[string]string {
	defs := make(map[string]string)
	for _, b := range spec.Bindings {
		defs[b.Kind] = spec.Defs
	}
	return defs
}
