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
}

type perlLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &perlLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind},
		Kinds:          perlKinds,
		DefsPackage:    "perl:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: isSupported,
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
	srcs, err := moduleSources(args, tree)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	tests, err := testSources(tree)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	if len(srcs) == 0 && len(tests) == 0 {
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, common.OwnsByName(args, ""))
	}
	libName, err := common.PackageTargetName(args)
	if args.Rel != "" {
		libName, err = DirTargetName(args.Rel)
	}
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	srcs = withoutOwned(args.File, libName, srcs)
	var claimants []common.Claimant
	if len(srcs) > 0 {
		claimants = append(claimants, common.Claimant{Name: libName, Source: args.Rel, Kind: LibraryKind})
	}
	testNames := make(map[string]string, len(tests))
	for _, src := range tests {
		name, testErr := TestTargetName(src)
		if testErr != nil {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, testErr)
			return language.GenerateResult{}
		}
		testNames[src] = name
		claimants = append(claimants, common.Claimant{Name: name, Source: src, Kind: TestKind})
	}
	if checkErr := common.CheckClaims(args.File, args.OtherGen, claimants); checkErr != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, checkErr)
		return language.GenerateResult{}
	}
	var result language.GenerateResult
	add := func(kind, name string, files []string) {
		r := rule.NewRule(kind, name)
		if kind == TestKind {
			common.SizeSmall(r)
		}
		r.SetAttr("srcs", files)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(common.ReadImports(args, languageName, files, ParseImports, rep)))
	}
	if len(srcs) > 0 {
		add(LibraryKind, libName, srcs)
	}
	for _, src := range tests {
		add(TestKind, testNames[src], []string{src})
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	common.MarkFixtureTestonly(args, result.Gen...)
	return common.MergeStaleOwned(args, result, kinds, common.OwnsByName(args, libName))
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
