package perl

import (
	"os"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const languageName = "perl"

var perlKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	TestKind:    common.LibraryKindInfo(),
	BinaryKind:  common.LibraryKindInfo(),
}

type perlLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &perlLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind, BinaryKind},
		Kinds:          perlKinds,
		DefsPackage:    "perl:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: isSupported,
		Places:         func(name string) bool { return isSupported(name) || common.HasExt(name, []string{testExt, scriptExt}) },
		IsStdLib:       IsStdLib,
		External:       "cpan",
		UnresolvedHint: "add a local one-source library or an exact # gazelle:resolve mapping",
		Generate:       generateRules,
	})}
}

func (l *perlLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind {
		return nil
	}
	pkg := ""
	if f != nil {
		pkg = f.Pkg
	}
	var specs []resolve.ImportSpec
	for _, src := range common.LocalSources(f, r, "srcs") {
		if isSupported(src) {
			specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: ModuleName(pkg, src)})
		}
	}
	return specs
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	if common.OwnedByAncestor(args.Config, args.Rel, libDir, testDir) {
		return language.GenerateResult{}
	}
	tree := common.SourceTree{FS: dirFS(args.Dir), Config: args.Config, Rel: args.Rel}
	return common.GeneratePackage(args, kinds, rep, common.PackagePlan{
		Language:    languageName,
		ProgramKind: BinaryKind,
		Sources: func() ([]string, []string, error) {
			srcs, err := moduleSources(args, tree)
			if err != nil {
				return nil, nil, err
			}
			tests, err := testSources(tree)
			return srcs, tests, err
		},
		Libraries: func(libName string, srcs []string) []common.PlannedRule {
			srcs = withoutOwned(args.File, libName, srcs)
			if len(srcs) == 0 {
				return nil
			}
			return []common.PlannedRule{common.PlanSources(LibraryKind, libName, args.Rel, srcs, ParseImports)}
		},
		Test: func(src string) (common.PlannedRule, error) {
			return common.PlanTest(TestKind, src, TestTargetName, ParseImports)
		},
		Programs: func() ([]common.PlannedRule, error) {
			programs, err := packagePrograms(args)
			return planPrograms(args, programs), err
		},
	})
}

func withoutOwned(file *rule.File, libName string, srcs []string) []string {
	if file == nil {
		return srcs
	}
	owned := make(map[string]bool)
	for _, r := range file.Rules {
		if r.Kind() != LibraryKind || r.Name() == libName {
			continue
		}
		for _, src := range common.LocalSources(file, r, "srcs") {
			owned[src] = true
		}
	}
	kept := srcs[:0:0]
	for _, src := range srcs {
		if !owned[src] {
			kept = append(kept, src)
		}
	}
	return kept
}

func moduleSources(args language.GenerateArgs, tree common.SourceTree) ([]string, error) {
	srcs, err := tree.Tree(libDir, isSupported)
	if err != nil {
		return nil, err
	}
	for _, name := range args.RegularFiles {
		if isSupported(name) {
			srcs = append(srcs, name)
		}
	}
	sort.Strings(srcs)
	return srcs, nil
}

var dirFS = os.DirFS

func testSources(tree common.SourceTree) ([]string, error) {
	tests, err := tree.Files(testDir, func(name string) bool { return strings.HasSuffix(name, testExt) })
	sort.Strings(tests)
	return tests, err
}

func init() { common.RegisterLanguage(NewLanguage) }
