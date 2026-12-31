package rego

import (
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const languageName = "rego"

const UnresolvedHint = "add a rego_library that declares that package or an exact # gazelle:resolve rego mapping"

var regoKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	TestKind:    common.LibraryKindInfo(),
}

func NewLanguage() language.Language {
	return common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          regoKinds,
		ExtraKinds:     []string{TestKind},
		DefsPackage:    "rego:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: func(name string) bool { return isSupported(name) && !IsTestSource(name) },
		IsTestSource:   IsTestSource,
		QualifiedIDs:   declaredPackage,
		Candidates:     Candidates,
		UnresolvedHint: UnresolvedHint,
		Generate:       generateRules,
	})
}

func declaredPackage(path string) ([]string, error) {
	content, err := common.ReadOptional(path)
	if pkg := ParsePackage(content); pkg != "" {
		return []string{pkg}, nil
	}
	return nil, err
}

func testSources(args language.GenerateArgs) (tests, shared, v0 map[string]bool) {
	tests, shared, v0 = make(map[string]bool), make(map[string]bool), make(map[string]bool)
	for _, name := range args.RegularFiles {
		if !isSupported(name) {
			continue
		}
		tests[name] = IsTestSource(name)
		content, err := common.ReadSource(filepath.Join(args.Dir, name))
		if err != nil {
			continue
		}
		rules := parseRules(content)
		tests[name] = tests[name] || rules.tests
		shared[name] = rules.tests && rules.others && !namedAsTest(name)
		v0[name] = rules.v0
	}
	return tests, shared, v0
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	tests, shared, v0 := testSources(args)
	result := common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource:     isSupported,
		SharedTests:  shared,
		Stale: func(r *rule.Rule) bool {
			srcs := r.AttrStrings("srcs")
			if r.Kind() != TestKind || len(srcs) != 1 || !strings.HasSuffix(r.Name(), inlineSuffix) {
				return false
			}
			name, err := testName(srcs[0])
			holds, present := tests[srcs[0]]
			return err == nil && name == r.Name() && present && !holds
		},
		DirName:      DirTargetName,
		DefinesMain:  func([]byte) bool { return false },
		ParseImports: ParseImports,
		Candidates:   Candidates,
		Wrap:         common.WrapImportSet,
		Tests: &common.TestSpec{
			Kind:       TestKind,
			IsSource:   isSupported,
			HoldsTests: func(name string) bool { return tests[name] },
			Name:       testName,
		},
	}, rep)
	for _, r := range result.Gen {
		if slices.ContainsFunc(r.AttrStrings("srcs"), func(src string) bool { return v0[src] }) {
			r.SetAttr("rego_version", 0)
		}
	}
	return result
}

func init() { common.RegisterLanguage(NewLanguage) }
