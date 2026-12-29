package julia

import (
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const UnresolvedHint = "run dx generate --apply if Project.toml lists the package and Manifest.bazel.json does not, add a julia_library named after the package, or an exact # gazelle:resolve julia <Name> <label> (for example @julia//:<Name>)"

var juliaKinds = map[string]rule.KindInfo{
	LibraryKind: {
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"deps": true,
			"srcs": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	},
	BinaryKind: entryKindInfo(),
	TestKind:   entryKindInfo("data"),
}

func entryKindInfo(extraMergeable ...string) rule.KindInfo {
	info := rule.KindInfo{
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"deps": true,
			"main": true,
			"srcs": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	}
	for _, attr := range extraMergeable {
		info.MergeableAttrs[attr] = true
	}
	return info
}

type juliaLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &juliaLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind, BinaryKind},
		Kinds:          juliaKinds,
		DefsPackage:    "julia:defs.bzl",
		ImportAttr:     "srcs",
		Places:         func(name string) bool { return strings.HasSuffix(name, sourceExt) },
		IsStdLib:       IsStdLib,
		External:       "julia",
		UnresolvedHint: UnresolvedHint,
		Generate:       generateRules,
	})}
}

func (l *juliaLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind || r.Name() == "" {
		return nil
	}
	return l.Indexed(r, f, []resolve.ImportSpec{{Lang: languageName, Imp: packageName(r)}})
}

func listSources(args language.GenerateArgs, dir string) ([]string, error) {
	var out []string
	err := common.WalkFollow(os.DirFS(args.Dir), dir, func(rel string, isDir bool) error {
		if !isDir {
			if strings.HasSuffix(rel, ".jl") {
				out = append(out, rel)
			}
			return nil
		}
		if common.IsFile(args.Config, path.Join(args.Rel, rel, ProjectFile)) {
			return fs.SkipDir
		}
		if common.HasBuildFile(args.Config, path.Join(args.Rel, rel)) {
			return fmt.Errorf("%s has its own BUILD file, so its files cannot belong to this package; remove it or move the files", rel)
		}
		return nil
	})
	sort.Strings(out)
	return out, err
}

func checkUUIDs(file string, deps map[string]string) error {
	for _, name := range slices.Sorted(maps.Keys(deps)) {
		if want, ok := StdlibUUID(name); ok && strings.ToLower(deps[name]) != want {
			return fmt.Errorf("%s: %s has uuid %s, but the standard library %s has %s; a dependency must not reuse the name of a standard library with another UUID", file, name, deps[name], name, want)
		}
	}
	return nil
}

type packageRules struct {
	rules   []*rule.Rule
	imports [][]string
	owns    func(*rule.Rule) bool
}

func (p *packageRules) add(r *rule.Rule, imports []string) {
	p.rules = append(p.rules, r)
	p.imports = append(p.imports, imports)
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	fail := func(err error) language.GenerateResult {
		rep.Fail(common.InPackage(args.Rel), "julia: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	adopting := newAdopter(args, kinds, rep)
	planned, err := planPackage(args, kinds, adopting, rep)
	if err != nil {
		return fail(err)
	}
	programs, err := packagePrograms(args, kinds)
	if err != nil {
		return fail(err)
	}
	var claimants []common.Claimant
	for _, r := range planned.rules {
		claimants = append(claimants, common.Claimant{Name: r.Name(), Source: args.Rel, Kind: r.Kind()})
	}
	claims, unclaimed := common.ProgramClaims(planPrograms(args, kinds, programs))
	claimants = append(claimants, claims...)
	lost := common.LostProgram(args, kinds)
	owns := func(r *rule.Rule) bool {
		if r.Kind() == BinaryKind {
			return lost(r)
		}
		return planned.owns(r)
	}
	left := common.WithoutStale(args, kinds, owns)
	if checkErr := common.CheckClaims(left.File, args.OtherGen, common.YieldClaims(left, languageName, claimants)); checkErr != nil {
		return fail(fmt.Errorf("%v; rename the handwritten rule or add # gazelle:exclude for this directory", checkErr))
	}
	for _, p := range unclaimed() {
		common.MarkFixtureTestonly(args, p.Rule)
		planned.add(p.Rule, common.ReadImports(args, languageName, p.Reads, p.Parse, rep))
	}
	rep.Adopt(adopting.adoption())
	result := language.GenerateResult{Gen: planned.rules}
	for _, imports := range planned.imports {
		result.Imports = append(result.Imports, common.WrapImportSet(imports))
	}
	return common.MergeStaleOwned(args, result, kinds, owns)
}

func dropManifestData(args language.GenerateArgs) {
	if args.File == nil {
		return
	}
	for _, r := range args.File.Rules {
		if r.Kind() == LibraryKind && !r.ShouldKeep() && !common.Commented(args.File, r) && slices.Equal(r.AttrStrings("data"), []string{ProjectFile}) {
			r.DelAttr("data")
		}
	}
}

func planPackage(args language.GenerateArgs, kinds map[string]rule.KindInfo, adopting *adopter, rep common.Reporter) (packageRules, error) {
	if !slices.Contains(args.RegularFiles, ProjectFile) {
		dropManifestData(args)
		return packageRules{owns: common.OwnsByName(args, "")}, nil
	}
	fail := func(format string, a ...any) (packageRules, error) { return packageRules{}, fmt.Errorf(format, a...) }
	projectPath := path.Join(args.Rel, ProjectFile)
	content, err := common.ReadSource(filepath.Join(args.Dir, ProjectFile))
	if err != nil {
		return fail("read %s: %v", ProjectFile, err)
	}
	project, err := ParseProject(projectPath, content)
	if err != nil {
		return fail("%v", err)
	}
	if project.Name == "" {
		lost := common.LostRule(args, kinds, func(file string) bool { return IsSrc(file) || IsTestSrc(file) }, couldWrite)
		return packageRules{owns: lost}, nil
	}
	srcs, err := listSources(args, SrcDir)
	if err != nil {
		return fail("%v", err)
	}
	name, testName := project.Name, project.Name+"_test"
	conventional := adopting.owns(name, testName)
	if len(srcs) == 0 {
		return packageRules{owns: conventional}, nil
	}
	entry := SrcDir + "/" + project.Name + ".jl"
	if !slices.Contains(srcs, entry) {
		return fail("%s has no %s, which the package %s needs as its entry file", ProjectFile, entry, project.Name)
	}
	if srcs = common.Placeable(args, kinds, srcs); !slices.Contains(srcs, entry) {
		return packageRules{owns: conventional}, nil
	}
	exts, err := listSources(args, ExtDir)
	if err != nil {
		return fail("%v", err)
	}
	tests, err := listSources(args, TestDir)
	if err != nil {
		return fail("%v", err)
	}
	exts, tests = common.Placeable(args, kinds, exts), common.Placeable(args, kinds, tests)
	if !slices.Contains(tests, TestEntry) {
		tests = nil
	}
	testPath := path.Join(args.Rel, TestDir, ProjectFile)
	var override *Project
	if tests != nil {
		switch raw, readErr := common.ReadSource(filepath.Join(args.Dir, TestDir, ProjectFile)); {
		case errors.Is(readErr, fs.ErrNotExist):
		case readErr != nil:
			return fail("read %s: %v", testPath, readErr)
		default:
			p, parseErr := ParseProject(testPath, raw)
			if parseErr != nil {
				return fail("%v", parseErr)
			}
			override = &p
		}
	}
	testDeps := project.TestDeps(override)
	if override == nil {
		testPath = projectPath
	}
	if checkErr := checkUUIDs(projectPath, project.Deps); checkErr != nil {
		return fail("%v", checkErr)
	}
	if tests != nil {
		if checkErr := checkUUIDs(testPath, testDeps); checkErr != nil {
			return fail("%v", checkErr)
		}
	}
	var owned []string
	planned := packageRules{}
	if srcs = adopting.sources(LibraryKind, name, entry, append(exts, srcs...)); len(srcs) > 0 {
		owned = append(owned, name)
		lib := rule.NewRule(LibraryKind, name)
		lib.SetAttr("srcs", srcs)
		lib.SetAttr("data", []string{ProjectFile})
		common.MarkFixtureTestonly(args, lib)
		planned.add(lib, slices.Sorted(maps.Keys(project.Deps)))
	}
	if tests == nil {
		owned = append(owned, testName)
	} else if tests = adopting.sources(TestKind, testName, TestEntry, tests); len(tests) == 0 {
		tests = nil
	}
	if tests != nil {
		owned = append(owned, testName)
		test := rule.NewRule(TestKind, testName)
		test.SetAttr("srcs", tests)
		if len(tests) > 1 {
			test.SetAttr("main", TestEntry)
		}
		data, dataErr := common.TestData(args, TestDir, ProjectFile, languageName, rep, func(file string) bool {
			return strings.HasSuffix(file, sourceExt) || file == path.Join(TestDir, ProjectFile)
		})
		if dataErr != nil {
			return fail("%v", dataErr)
		}
		common.NewEntries(args, kinds).Set(test, "data", data, func(_ string, kind common.EntryKind) bool { return kind == common.MissingEntry })
		planned.add(test, append([]string{name}, slices.Sorted(maps.Keys(testDeps))...))
	}
	planned.owns = adopting.owns(owned...)
	return planned, nil
}

func init() { common.RegisterLanguage(NewLanguage) }
