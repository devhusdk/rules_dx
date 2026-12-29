package perl

import (
	"os"
	"path"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/perl/corelist"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	languageName   = "perl"
	runfilesModule = "Runfiles"
)

var perlKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo("data", includesAttr),
	TestKind:    common.LibraryKindInfo(),
	BinaryKind:  common.LibraryKindInfo(),
}

type perlLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	l := &perlLang{}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind, BinaryKind},
		Kinds:          perlKinds,
		DefsPackage:    "perl:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: isSupported,
		Places: func(name string) bool {
			return isSupported(name) || common.HasExt(name, append([]string{testExt}, programExts...))
		},
		IsStdLib:       corelist.IsModule,
		External:       "cpan",
		UnresolvedHint: "add a local one-source library or an exact # gazelle:resolve mapping",
		Generate:       generateRules,
		Resolve:        l.Resolve,
	})
	return l
}

func (l *perlLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer common.KeepDeps(c, from, r)
	spec := l.ResolveSpecFor(c, r, from)
	spec.WellKnown = map[string]string{runfilesModule: common.RulesDxLabel(c, "perl", "runfiles").String()}
	names, _ := common.UnwrapImportSet(raw)
	for _, name := range names {
		if local, found := strings.CutPrefix(name, localPrefix); found {
			spec.WellKnown[name] = label.New(from.Repo, from.Pkg, local).String()
		}
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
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
	return l.Indexed(r, f, specs)
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	rep.Adopt(adoption(args))
	requireTestFolders(args, rep)
	if common.OwnedByAncestor(args.Config, args.Rel, libDir, testDir, authorTestDir) {
		return language.GenerateResult{}
	}
	tree := common.SourceTree{FS: dirFS(args.Dir), Config: args.Config, Rel: args.Rel}
	var data []string
	var support testSupport
	return common.GeneratePackage(args, kinds, rep, common.PackagePlan{
		Language:      languageName,
		ProgramKind:   BinaryKind,
		SupportSuffix: supportSuffix,
		Sources: func() ([]string, []string, error) {
			srcs, err := moduleSources(args, tree)
			if err != nil {
				return nil, nil, err
			}
			if len(srcs) > 0 {
				if data, err = filesBesideModules(args, tree, srcs, rep); err != nil {
					return nil, nil, err
				}
			}
			tests, err := testSources(tree)
			if err == nil {
				support, err = findTestSupport(args, tree, kinds, srcs, tests, rep)
			}
			return srcs, tests, err
		},
		Libraries: func(libName string, srcs []string) []common.PlannedRule {
			left := common.FileOwners(args, kinds).Left(srcs, LibraryKind, libName)
			if len(left) == 0 {
				return support.library(args)
			}
			lib := common.PlanSources(LibraryKind, libName, args.Rel, left, ParseImports)
			listed := unlistedData(args, libName, data)
			setLibraryData(args, lib.Rule, append(listed, libData.Nested(args.Config, moduleRoot(args.Rel))...))
			common.CarryAttr(args.File, lib.Rule, includesAttr)
			return append([]common.PlannedRule{lib}, support.library(args)...)
		},
		Test: func(src string) (common.PlannedRule, error) {
			return common.PlanTest(TestKind, src, TestTargetName, support.parseTest)
		},
		Programs: func() ([]common.PlannedRule, error) {
			programs, err := packagePrograms(args)
			return planPrograms(args, programs), err
		},
	})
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
	var tests []string
	for _, dir := range []string{testDir, authorTestDir} {
		found, err := tree.Tree(dir, func(name string) bool { return strings.HasSuffix(name, testExt) })
		if err != nil {
			return nil, err
		}
		tests = append(tests, found...)
	}
	sort.Strings(tests)
	return tests, nil
}

var testData = common.TestDataSpec{
	Folders:      []string{testDir},
	IsTest:       func(_, name string) bool { return path.Ext(name) == testExt },
	IsSource:     isSupported,
	TestExcludes: []string{"**/*" + testExt},
	NestedOnly:   true,
}

var libData = common.TestDataSpec{
	Folders:      []string{libDir},
	IsTest:       func(_, name string) bool { return path.Ext(name) == testExt },
	IsSource:     isSupported,
	TestExcludes: []string{"**/*" + testExt},
	NestedOnly:   true,
	NoTests:      true,
	Group:        "runtime_data",
	Owned:        func(c *config.Config, root string) bool { return !holdsModules(c, root) },
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterTestData(testData)
	common.RegisterTestData(libData)
}
