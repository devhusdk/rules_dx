package common

import (
	"maps"
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"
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

func IDLBindings(prefix, rustAttr string, oneSchema bool) []IDLBinding {
	all := []IDLBinding{
		{prefix + "_cc_library", "_cc", "rules_cc", "deps", false},
		{prefix + "_java_library", "_java", "rules_java", "deps", false},
		{prefix + "_rust_library", "_rust", "rules_rust", rustAttr, oneSchema},
	}
	var out []IDLBinding
	for _, b := range all {
		if rustAttr == "" && b.Infix == "_rust" {
			continue
		}
		out = append(out, b)
	}
	return out
}

func idlBindingKinds(spec IDLSpec) map[string]rule.KindInfo {
	kinds := map[string]rule.KindInfo{spec.Kind: LibraryKindInfo()}
	for _, b := range spec.Bindings {
		kinds[b.Kind] = rule.KindInfo{
			MatchAttrs:     []string{b.Attr},
			NonEmptyAttrs:  map[string]bool{b.Attr: true},
			MergeableAttrs: map[string]bool{b.Attr: true},
		}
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
			if b.Attr == "library" {
				r.SetAttr("library", ":"+lib.Name())
			} else {
				r.SetAttr("deps", []string{":" + lib.Name()})
			}
			InheritTestonly(args.File, LibraryKindInfo(), lib, r)
			r.SetAttr("visibility", []string{"//visibility:public"})
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, nil)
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
	return NewSingleLang(SingleLangSpec{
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
	})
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
