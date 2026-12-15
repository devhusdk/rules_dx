package elixir

import (
	"io/fs"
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

const UnresolvedHint = "add an elixir_app that defines that module, a # gazelle:resolve elixir mapping on the module or a prefix of it (for example # gazelle:resolve elixir Jason @jason//:erlang_app)"

const unnamedHint = "name the handwritten elixir_app, for example name = \"erlang_app\", so dx generate can merge into it"

func ruleKind() rule.KindInfo {
	return rule.KindInfo{
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"deps": true,
			"srcs": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	}
}

var elixirKinds = map[string]rule.KindInfo{
	AppKind:  ruleKind(),
	TestKind: ruleKind(),
}

type elixirLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &elixirLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    AppKind,
		ExtraKinds:     []string{TestKind},
		Kinds:          elixirKinds,
		DefsPackage:    "elixir:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: func(src string) bool { return strings.HasSuffix(src, ".ex") },
		QualifiedIDs:   definedModules,
		IsStdLib:       IsStdLib,
		External:       "hex",
		Candidates:     Candidates,
		UnresolvedHint: UnresolvedHint,
		Generate:       generateRules,
	})}
}

func definedModules(path string) []string {
	content, err := common.ReadSource(path)
	if err != nil {
		return nil
	}
	return ParseDefinitions(content)
}

func (l *elixirLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Name() == "" {
		return nil
	}
	return l.SingleLang.Imports(c, r, f)
}

func listSources(root, dir string, buildFiles []string, keep func(string) bool) ([]string, error) {
	target, err := filepath.EvalSymlinks(filepath.Join(root, dir))
	if err != nil {
		return nil, nil
	}
	var out []string
	err = filepath.WalkDir(target, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() && p != target {
			for _, name := range append([]string{MixFile}, buildFiles...) {
				if _, err := os.Stat(filepath.Join(p, name)); err == nil {
					return filepath.SkipDir
				}
			}
			return nil
		}
		sub, err := filepath.Rel(target, p)
		if err != nil {
			return err
		}
		rel := filepath.ToSlash(filepath.Join(dir, sub))
		if !d.IsDir() && keep(rel) {
			out = append(out, rel)
		}
		return nil
	})
	sort.Strings(out)
	return out, err
}

var mixOutputDirs = []string{"deps", "_build"}

func inMixOutput(root, rel string) bool {
	if rel == "" {
		return false
	}
	parts := strings.Split(rel, "/")
	for i, part := range parts {
		if !slices.Contains(mixOutputDirs, part) {
			continue
		}
		parent := filepath.Join(append([]string{root}, parts[:i]...)...)
		if _, err := os.Stat(filepath.Join(parent, MixFile)); err == nil {
			return true
		}
	}
	return false
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	if !slices.Contains(args.RegularFiles, MixFile) || inMixOutput(args.Config.RepoRoot, args.Rel) {
		return language.GenerateResult{}
	}
	fail := func(format string, a ...any) language.GenerateResult {
		rep.Fail(common.InPackage(args.Rel), "elixir: %s: "+format, append([]any{args.Rel}, a...)...)
		return language.GenerateResult{}
	}
	manifest, err := common.ReadSource(filepath.Join(args.Dir, MixFile))
	if err != nil {
		return fail("read %s: %v", MixFile, err)
	}
	mix := ParseMix(manifest)
	if mix.Umbrella {
		return common.MergeStaleOwned(args.File, language.GenerateResult{}, kinds, Owns)
	}
	lib, err := listSources(args.Dir, LibDir, args.Config.ValidBuildFileNames, IsLibSource)
	if err != nil {
		return fail("%v", err)
	}
	tests, err := listSources(args.Dir, TestDir, args.Config.ValidBuildFileNames, IsTestSource)
	if err != nil {
		return fail("%v", err)
	}
	if len(lib) == 0 && len(tests) == 0 {
		return common.MergeStaleOwned(args.File, language.GenerateResult{}, kinds, Owns)
	}
	if len(tests) > 0 {
		helper := TestDir + "/" + TestHelper
		if _, err := os.Stat(filepath.Join(args.Dir, helper)); err == nil {
			tests = append(tests, helper)
			sort.Strings(tests)
		}
	}
	if mix.App == "" {
		return fail("%s has no literal app: atom; set app: :name in project/0", MixFile)
	}
	hint := ""
	if args.Rel == "" {
		hint = mix.App
	}
	name, err := common.PackageTargetName(args, hint)
	if err != nil {
		return fail("%v", err)
	}
	testName := name + "_test"
	if args.File != nil {
		var existingTests []*rule.Rule
		for _, r := range args.File.Rules {
			switch r.Kind() {
			case AppKind:
				if r.Name() == "" {
					return fail("unnamed elixir_app; %s", unnamedHint)
				}
				if r.AttrString("app_name") == mix.App {
					name = r.Name()
				}
			case TestKind:
				existingTests = append(existingTests, r)
			}
		}
		if len(existingTests) == 1 && underTestDir(existingTests[0]) {
			testName = existingTests[0].Name()
		}
	}
	var claimants []common.Claimant
	if len(lib) > 0 {
		claimants = append(claimants, common.Claimant{Name: name, Source: args.Rel, Kind: AppKind})
	}
	if len(tests) > 0 {
		claimants = append(claimants, common.Claimant{Name: testName, Source: args.Rel, Kind: TestKind})
	}
	if err := common.CheckClaims(args.File, args.OtherGen, claimants); err != nil {
		return fail("%v; rename the handwritten rule or add # gazelle:exclude for this directory", err)
	}
	var result language.GenerateResult
	if len(lib) > 0 {
		imports, err := external(args.Dir, lib)
		if err != nil {
			return fail("%v", err)
		}
		r := rule.NewRule(AppKind, name)
		r.SetAttr("srcs", lib)
		r.SetAttr("app_name", mix.App)
		if mix.Version != "" {
			r.SetAttr("app_version", mix.Version)
		}
		if mix.Mod != "" {
			r.SetAttr("app_module", mix.Mod)
		}
		if common.FixtureTestonly(args.Config, args.Rel) {
			r.SetAttr("testonly", true)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(imports))
	}
	if len(tests) > 0 {
		imports, err := external(args.Dir, tests)
		if err != nil {
			return fail("%v", err)
		}
		r := rule.NewRule(TestKind, testName)
		r.SetAttr("srcs", tests)
		r.SetAttr("size", "small")
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(imports))
	}
	return common.MergeStaleOwned(args.File, result, kinds, Owns)
}

func underTestDir(r *rule.Rule) bool {
	srcs := r.AttrStrings("srcs")
	if len(srcs) == 0 {
		return false
	}
	for _, src := range srcs {
		if !isLocal(src) || !strings.HasPrefix(src, TestDir+"/") {
			return false
		}
	}
	return true
}

func external(root string, files []string) ([]string, error) {
	defs := make(map[string]bool)
	refs := make(map[string]bool)
	for _, file := range files {
		content, err := common.ReadSource(filepath.Join(root, file))
		if err != nil {
			return nil, err
		}
		info := analyze(content)
		for _, d := range info.defs {
			defs[d] = true
		}
		for _, r := range info.refs {
			refs[r] = true
		}
	}
	out := make([]string, 0, len(refs))
	for name := range refs {
		if !defs[name] {
			out = append(out, name)
		}
	}
	sort.Strings(out)
	return out, nil
}

func init() { common.RegisterLanguage(NewLanguage) }
