package common

import (
	"path/filepath"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type ClassLangSpec struct {
	LanguageName   string
	LibraryKind    string
	MainRule       string
	Android        bool
	DefsPackage    string
	UnresolvedHint string
	Exts           []string
	TestSuffixes   []string
	ClassIDs       bool
	OwnsByName     bool
	PackageIDs     bool
	Parse          func(content []byte) ParsedSource
	IsStdLib       func(name string) bool
	Candidates     func(name string) []string
	OrderSrcs      func(name string, sources []string, contents map[string][]byte, parsed map[string]ParsedSource) ([]string, error)
	MakeRule       func(name string, sources []string, headers []string) *rule.Rule
	External       string
	Tests          *TestSpec
	TestClass      bool
	Binary         bool
}

func className(expr string) string { return expr[strings.LastIndex(expr, ".")+1:] }

func setMainClass(r, old *rule.Rule, _ string, _ []byte, parsed ParsedSource) error {
	if parsed.MainClass == "" {
		return nil
	}
	if old == nil || className(old.AttrString("main_class")) == className(parsed.MainClass) {
		r.SetAttr("main_class", parsed.MainClass)
	} else if written := old.Attr("main_class"); written != nil {
		r.SetAttr("main_class", written)
	}
	return nil
}

func (s ClassLangSpec) Spec() SingleLangSpec {
	isSource := func(name string) bool { return HasExt(name, s.Exts) }
	isTest := func(name string) bool { return IsTestSource(name, s.Exts, s.TestSuffixes) }
	identity := func(name string) string { return ClassIdentity(name, s.Exts) }
	var parsed map[string]ParsedSource
	if s.PackageIDs {
		parsed = make(map[string]ParsedSource)
	}
	var tests *TestSpec
	if s.Tests != nil {
		t := *s.Tests
		if t.IsSource == nil {
			t.IsSource = func(name string) bool { return isSource(name) && isTest(name) }
		}
		if s.TestClass {
			t.Make = func(name, src string, _ []byte, parsed ParsedSource) (*rule.Rule, error) {
				if parsed.PackageErr != nil {
					return nil, parsed.PackageErr
				}
				class := identity(src)
				if parsed.Package != "" {
					class = parsed.Package + "." + class
				}
				r := rule.NewRule(t.Kind, name)
				r.SetAttr("srcs", []string{src})
				r.SetAttr("test_class", class)
				return r, nil
			}
		}
		tests = &t
	}
	var binaries *BinarySpec
	if s.Binary {
		binaries = &BinarySpec{Make: setMainClass}
	}
	spec := SingleLangSpec{
		LanguageName:   s.LanguageName,
		LibraryKind:    s.LibraryKind,
		Kinds:          map[string]rule.KindInfo{s.LibraryKind: LibraryKindInfo()},
		DefsPackage:    s.DefsPackage,
		ImportAttr:     "srcs",
		IsImportSource: isSource,
		IsTestSource:   isTest,
		IsStdLib:       s.IsStdLib,
		UnresolvedHint: s.UnresolvedHint,
		Candidates:     s.Candidates,
		External:       s.External,
		Generate: func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
			return GenerateSingleDir(args, kinds, SingleDirSpec{
				LanguageName: s.LanguageName,
				LibraryKind:  s.LibraryKind,
				IsSource:     func(name string) bool { return isSource(name) && !isTest(name) },
				DirName:      DirTargetName,
				Parse:        s.Parse,
				MainRule:     s.MainRule,
				MainPhrase:   "main-bearing sources",
				IsStdLib:     s.IsStdLib,
				Candidates:   s.Candidates,
				OrderSrcs:    s.OrderSrcs,
				MakeRule:     s.MakeRule,
				Android:      s.Android,
				OwnsByName:   s.OwnsByName,
				Wrap:         WrapImportSet,
				Tests:        tests,
				Binaries:     binaries,
				Parsed:       parsed,
			}, rep)
		},
	}
	if tests != nil {
		if s.TestClass {
			spec.Kinds[tests.Kind] = LibraryKindInfo("test_class")
		} else {
			spec.Kinds[tests.Kind] = LibraryKindInfo()
		}
		spec.ExtraKinds = append(spec.ExtraKinds, tests.Kind)
	}
	if s.Binary {
		spec.Kinds[s.MainRule] = LibraryKindInfo("main_class")
		spec.ExtraKinds = append(spec.ExtraKinds, s.MainRule)
	}
	if s.ClassIDs {
		spec.Identity = identity
	}
	if s.PackageIDs {
		spec.Source = func(path string) ([]string, SourceAPI, error) {
			src, ok := parsed[path]
			if ok {
				delete(parsed, path)
			} else {
				content, err := ReadOptional(path)
				if content == nil {
					return nil, SourceAPI{}, err
				}
				src = s.Parse(content)
			}
			if src.PackageErr != nil || src.Package == "" {
				return nil, src.API, nil
			}
			return []string{src.Package, src.Package + "." + identity(filepath.Base(path))}, src.API, nil
		}
	}
	return spec
}

func NewClassLang(s ClassLangSpec) *SingleLang { return NewSingleLang(s.Spec()) }
