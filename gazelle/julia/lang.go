package julia

import (
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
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

const UnresolvedHint = "run the julia_pkg_resolve target if Project.toml lists the package and Manifest.bazel.json does not, add a julia_library named after the package, or an exact # gazelle:resolve julia <Name> <label> (for example @julia//:<Name>)"

var juliaKinds = map[string]rule.KindInfo{
	LibraryKind: {
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"deps": true,
			"srcs": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	},
	TestKind: {
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"deps": true,
			"main": true,
			"srcs": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	},
}

type juliaLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &juliaLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind},
		Kinds:          juliaKinds,
		DefsPackage:    "julia:defs.bzl",
		ImportAttr:     "srcs",
		IsStdLib:       IsStdLib,
		External:       "julia",
		UnresolvedHint: UnresolvedHint,
		Generate:       generateRules,
	})}
}

func (l *juliaLang) Imports(_ *config.Config, r *rule.Rule, _ *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind || r.Name() == "" {
		return nil
	}
	return []resolve.ImportSpec{{Lang: languageName, Imp: r.Name()}}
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
		if common.IsFile(args.Config, path(args.Rel, rel, ProjectFile)) {
			return fs.SkipDir
		}
		if common.HasBuildFile(args.Config, path(args.Rel, rel)) {
			return fmt.Errorf("%s has its own BUILD file, so its files cannot belong to this package; remove it or move the files", rel)
		}
		return nil
	})
	sort.Strings(out)
	return out, err
}

func checkUUIDs(path string, deps map[string]string) error {
	for _, name := range slices.Sorted(maps.Keys(deps)) {
		if want, ok := StdlibUUID(name); ok && strings.ToLower(deps[name]) != want {
			return fmt.Errorf("%s: %s has uuid %s, but the standard library %s has %s; a dependency must not reuse the name of a standard library with another UUID", path, name, deps[name], name, want)
		}
	}
	return nil
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	if !slices.Contains(args.RegularFiles, ProjectFile) {
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, common.OwnsByName(args, ""))
	}
	fail := func(format string, a ...any) language.GenerateResult {
		rep.Fail(common.InPackage(args.Rel), "julia: %s: "+format, append([]any{args.Rel}, a...)...)
		return language.GenerateResult{}
	}
	projectPath := path(args.Rel, ProjectFile)
	content, err := common.ReadSource(filepath.Join(args.Dir, ProjectFile))
	if err != nil {
		return fail("read %s: %v", ProjectFile, err)
	}
	project, err := ParseProject(projectPath, content)
	if err != nil {
		return fail("%v", err)
	}
	if project.Name == "" {
		lost := common.LostEntry(args, kinds, func(file string) bool { return IsSrc(file) || IsTestSrc(file) }, "data")
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, func(r *rule.Rule) bool {
			return lost(r) && (r.Attr("data") == nil || common.SameExpr(r.Attr("data"), rule.ExprFromValue([]string{ProjectFile})))
		})
	}
	srcs, err := listSources(args, SrcDir)
	if err != nil {
		return fail("%v", err)
	}
	if len(srcs) == 0 {
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, Owns)
	}
	entry := SrcDir + "/" + project.Name + ".jl"
	if !slices.Contains(srcs, entry) {
		return fail("%s has no %s, which the package %s needs as its entry file", ProjectFile, entry, project.Name)
	}
	exts, err := listSources(args, ExtDir)
	if err != nil {
		return fail("%v", err)
	}
	tests, err := listSources(args, TestDir)
	if err != nil {
		return fail("%v", err)
	}
	if !slices.Contains(tests, TestEntry) {
		tests = nil
	}
	testPath := path(args.Rel, TestDir, ProjectFile)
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
	name := project.Name
	testName := name + "_test"
	claimants := []common.Claimant{{Name: name, Source: args.Rel, Kind: LibraryKind}}
	if tests != nil {
		claimants = append(claimants, common.Claimant{Name: testName, Source: args.Rel, Kind: TestKind})
	}
	if checkErr := common.CheckClaims(args.File, args.OtherGen, claimants); checkErr != nil {
		return fail("%v; rename the handwritten rule or add # gazelle:exclude for this directory", checkErr)
	}
	var result language.GenerateResult
	lib := rule.NewRule(LibraryKind, name)
	lib.SetAttr("srcs", append(exts, srcs...))
	lib.SetAttr("data", []string{ProjectFile})
	common.MarkFixtureTestonly(args, lib)
	result.Gen = append(result.Gen, lib)
	result.Imports = append(result.Imports, common.WrapImportSet(slices.Sorted(maps.Keys(project.Deps))))
	if tests != nil {
		test := rule.NewRule(TestKind, testName)
		common.SizeSmall(test)
		test.SetAttr("srcs", tests)
		if len(tests) > 1 {
			test.SetAttr("main", TestEntry)
		}
		result.Gen = append(result.Gen, test)
		result.Imports = append(result.Imports, common.WrapImportSet(append([]string{name}, slices.Sorted(maps.Keys(testDeps))...)))
	}
	return common.MergeStaleOwned(args, result, kinds, Owns)
}

func path(rel string, parts ...string) string {
	return strings.TrimPrefix(rel+"/"+strings.Join(parts, "/"), "/")
}

func init() { common.RegisterLanguage(NewLanguage) }
