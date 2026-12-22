package perl

import (
	"context"
	"os"
	"path/filepath"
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
	excludes []string
}

func NewLanguage() language.Language {
	l := &perlLang{}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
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
		Generate: func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
			return generateRules(args, kinds, rep, l.excludes)
		},
		ConfigureExt: func(_ *config.Config, rel string, f *rule.File, _ common.Reporter) {
			l.excludes = common.AppendExcludes(l.excludes, rel, f)
		},
	})
	return l
}

func (l *perlLang) Before(ctx context.Context) {
	l.excludes = nil
	l.SingleLang.Before(ctx)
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
	for _, src := range r.AttrStrings("srcs") {
		if isSupported(src) {
			specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: ModuleName(pkg, src)})
		}
	}
	return specs
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter, excludes []string) language.GenerateResult {
	if common.OwnedByAncestor(args.Config, args.Rel, libDir, testDir) {
		return language.GenerateResult{}
	}
	tree := common.SourceTree{FS: dirFS(args.Dir), Config: args.Config, Rel: args.Rel, Excludes: excludes}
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
		return common.MergeStaleOwned(args.File, language.GenerateResult{}, kinds, ownsStale(args, ""))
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
		name, err := TestTargetName(src)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
			return language.GenerateResult{}
		}
		testNames[src] = name
		claimants = append(claimants, common.Claimant{Name: name, Source: src, Kind: TestKind})
	}
	if err := common.CheckClaims(args.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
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
	return common.MergeStaleOwned(args.File, result, kinds, ownsStale(args, libName))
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
		for _, src := range r.AttrStrings("srcs") {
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

func ownsStale(args language.GenerateArgs, libName string) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		if r.Name() == libName {
			return true
		}
		for _, src := range r.AttrStrings("srcs") {
			if _, err := os.Stat(filepath.Join(args.Dir, filepath.FromSlash(src))); err == nil {
				return false
			}
		}
		return true
	}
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
