package elixir

import (
	"cmp"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/erlang"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const UnresolvedHint = "add an elixir_app that defines that module, a # gazelle:resolve elixir mapping on the module or a prefix of it (for example # gazelle:resolve elixir Jason @hex//jason)"

const unnamedHint = "name the handwritten elixir_app, for example after its application, so dx generate can merge into it"

func ruleKind(extraMergeable ...string) rule.KindInfo {
	info := common.LibraryKindInfo(extraMergeable...)
	info.MatchAttrs = nil
	return info
}

var sourceKinds = map[string]rule.KindInfo{
	AppKind:  ruleKind("data", "mix_config", "no_warn_undefined"),
	TestKind: ruleKind("data"),
}

var elixirKinds = map[string]rule.KindInfo{
	AppKind:  sourceKinds[AppKind],
	TestKind: sourceKinds[TestKind],
	EscriptKind: {
		NonEmptyAttrs:  map[string]bool{"main_module": true},
		MergeableAttrs: map[string]bool{"app": true, "main_module": true},
	},
	BinaryKind: {
		NonEmptyAttrs:  map[string]bool{"app": true},
		MergeableAttrs: map[string]bool{"app": true, "runtime_config": true},
	},
}

type elixirLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &elixirLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    AppKind,
		ExtraKinds:     []string{TestKind, EscriptKind, BinaryKind},
		Kinds:          elixirKinds,
		DefsPackage:    "elixir:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: func(src string) bool { return path.Ext(src) == ".ex" || path.Ext(src) == erlExt },
		QualifiedIDs:   definedModules,
		IsStdLib:       IsStdLib,
		External:       "hex",
		Candidates:     Candidates,
		OneProvider:    true,
		LockedPrefixes: true,
		Peers:          []string{"erlang"},
		UnresolvedHint: UnresolvedHint,
		Generate:       generateRules,
	})}
}

func definedModules(path string) ([]string, error) {
	if filepath.Ext(path) == erlExt {
		return []string{erlangModuleOf(filepath.ToSlash(path))}, nil
	}
	content, err := common.ReadOptional(path)
	return ParseDefinitions(content), err
}

func (l *elixirLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Name() == "" {
		return nil
	}
	specs := l.SingleLang.Imports(c, r, f)
	if r.Kind() == AppKind {
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: common.ErlangAppImport + appName(r)})
	}
	return l.Indexed(r, f, specs)
}

func appName(r *rule.Rule) string { return cmp.Or(r.AttrString("app_name"), r.Name()) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	if common.InMixOutput(args.Config, args.Rel) {
		return language.GenerateResult{}
	}
	rep.Adopt(adoption())
	ownsNothingBut := func(placed ...string) func(*rule.Rule) bool {
		return func(r *rule.Rule) bool {
			return Owns(r) && common.AllMatch(common.LocalSources(args.File, r, "srcs"), func(src string) bool {
				return isTestHelper(src) || slices.Contains(placed, src) || !common.IsFile(args.Config, path.Join(args.Rel, src))
			})
		}
	}
	if !slices.Contains(args.RegularFiles, MixFile) {
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, common.OwnsByName(args, ""), writtenPrograms(args.File)...)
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
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, ownsNothingBut(), writtenPrograms(args.File)...)
	}
	lib, err := common.ProjectFiles(args, LibDir, MixFile, IsLibSource)
	if err != nil {
		return fail("%v", err)
	}
	erlangFiles, err := erlangSources(args)
	if err != nil {
		return fail("%v", err)
	}
	erlangFiles = slices.DeleteFunc(erlangFiles, inErlangRule(common.FileOwners(args, kinds)))
	if len(lib) > 0 || !common.AllMatch(erlangFiles, isErlangHeader) {
		lib = append(lib, erlangFiles...)
		sort.Strings(lib)
	}
	tests, err := common.ProjectFiles(args, TestDir, MixFile, IsTestSource)
	if err != nil {
		return fail("%v", err)
	}
	support, err := common.ProjectFiles(args, TestDir, MixFile, func(file string) bool {
		return isSupportSource(file) && slices.ContainsFunc(mix.SupportDirs, func(dir string) bool {
			return file == dir || strings.HasPrefix(file, dir+"/")
		})
	})
	if err != nil {
		return fail("%v", err)
	}
	lib, tests, support = common.Placeable(args, kinds, lib), common.Placeable(args, kinds, tests), common.Placeable(args, kinds, support)
	if len(lib) == 0 && len(tests) == 0 {
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, ownsNothingBut(), writtenPrograms(args.File)...)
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
	testName := name + testSuffix
	if args.File != nil {
		var existingTests []*rule.Rule
		for _, r := range args.File.Rules {
			switch r.Kind() {
			case AppKind:
				if r.Name() == "" {
					return fail("unnamed elixir_app; %s", unnamedHint)
				}
			case TestKind:
				existingTests = append(existingTests, r)
			}
		}
		if len(existingTests) == 1 && underTestDir(existingTests[0]) {
			testName = existingTests[0].Name()
		}
	}
	supportName := name + supportSuffix
	owners := common.FileOwners(args, kinds)
	names := owners.AppTargets(args.File, AppKind, mix.App, name, lib, appName)
	lib, tests = owners.NotHeld(lib, AppKind, names...), owners.NotHeld(tests, TestKind, testName)
	support = owners.NotHeld(support, AppKind, supportName)
	helper := TestDir + "/" + TestHelper
	if len(tests) > 0 && common.IsFile(args.Config, path.Join(args.Rel, helper)) {
		tests = append(tests, helper)
		sort.Strings(tests)
	}
	var claimants []common.Claimant
	escript, server, serverApp := "", "", ""
	if len(lib) > 0 {
		for _, app := range names {
			claimants = append(claimants, common.Claimant{Name: app, Source: args.Rel, Kind: AppKind})
		}
		if mix.Escript != "" && !hasOtherEscript(args.File, names[0]+cliSuffix) {
			escript = names[0] + cliSuffix
			claimants = append(claimants, common.Claimant{Name: escript, Source: args.Rel, Kind: EscriptKind})
		}
		if mix.Mod != "" {
			server, serverApp = common.ServerOf(args, BinaryKind, names, testName, escript)
		}
		if server != "" {
			claimants = append(claimants, common.Claimant{Name: server, Source: args.Rel, Kind: BinaryKind})
		}
	}
	if len(support) > 0 {
		claimants = append(claimants, common.Claimant{Name: supportName, Source: args.Rel, Kind: AppKind})
	}
	if len(tests) > 0 {
		claimants = append(claimants, common.Claimant{Name: testName, Source: args.Rel, Kind: TestKind})
	}
	if checkErr := common.CheckClaims(args.File, args.OtherGen, claimants); checkErr != nil {
		return fail("%v; rename the handwritten rule or add # gazelle:exclude for this directory", checkErr)
	}
	var result language.GenerateResult
	phoenix := false
	if len(lib) > 0 {
		imports, infos, externalErr := external(args.Dir, mix.App, lib)
		if externalErr != nil {
			return fail("%v", externalErr)
		}
		imports = append(imports, appRefs(mix.Deps...)...)
		phoenix = slices.ContainsFunc(infos, func(info fileInfo) bool { _, uses := info.refs[phoenixEndpoint]; return uses })
		data, dataErr := compileData(args, lib, infos)
		if dataErr != nil {
			return fail("%v", dataErr)
		}
		mixConfig, configErr := mixConfigFiles(args)
		if configErr != nil {
			return fail("%v", configErr)
		}
		entries := common.NewEntries(args, kinds)
		for _, app := range names {
			r := rule.NewRule(AppKind, app)
			r.SetAttr("srcs", lib)
			if len(mixConfig) > 0 {
				r.SetAttr("mix_config", mixConfig)
			}
			entries.Set(r, "data", data, func(_ string, kind common.EntryKind) bool { return kind == common.MissingEntry })
			if app != mix.App {
				r.SetAttr("app_name", mix.App)
			}
			if mix.Version != "" {
				r.SetAttr("app_version", mix.Version)
			}
			if mix.Mod != "" {
				r.SetAttr("app_module", mix.Mod)
			}
			if mix.Env != "" {
				r.SetAttr("app_env", mix.Env)
			}
			if len(mix.ExtraApps) > 0 {
				r.SetAttr("extra_apps", mix.ExtraApps)
			}
			if len(mix.NoWarnUndefined) > 0 {
				r.SetAttr("no_warn_undefined", mix.NoWarnUndefined)
			}
			common.MarkFixtureTestonly(args, r)
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, common.WrapRefImportSet(imports))
		}
	}
	if len(support) > 0 {
		imports, _, externalErr := external(args.Dir, mix.App, support)
		if externalErr != nil {
			return fail("%v", externalErr)
		}
		mixConfig, configErr := mixConfigFiles(args)
		if configErr != nil {
			return fail("%v", configErr)
		}
		imports = append(imports, appRefs(mix.TestDeps...)...)
		if len(names) == 1 && len(lib) > 0 {
			imports = append(imports, appRefs(mix.App)...)
		}
		r := rule.NewRule(AppKind, supportName)
		r.SetAttr("srcs", support)
		r.SetAttr("testonly", true)
		if len(mixConfig) > 0 {
			r.SetAttr("mix_config", mixConfig)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapRefImportSet(imports))
	}
	if len(tests) > 0 {
		imports, _, externalErr := external(args.Dir, mix.App, tests)
		if externalErr != nil {
			return fail("%v", externalErr)
		}
		data, dataErr := common.TestData(args, TestDir, MixFile, languageName, rep, func(file string) bool {
			return IsTestSource(file) || slices.Contains(tests, file) || slices.Contains(lib, file) || slices.Contains(support, file)
		})
		if dataErr != nil {
			return fail("%v", dataErr)
		}
		r := rule.NewRule(TestKind, testName)
		r.SetAttr("srcs", tests)
		common.NewEntries(args, kinds).Set(r, "data", data, func(_ string, kind common.EntryKind) bool { return kind == common.MissingEntry })
		imports = append(imports, appRefs(mix.TestDeps...)...)
		if len(names) == 1 {
			imports = append(imports, appRefs(mix.App)...)
		}
		if len(support) > 0 {
			imports = append(imports, appRefs(supportName)...)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapRefImportSet(imports))
	}
	if escript != "" {
		result.Gen = append(result.Gen, escriptRule(escript, names[0], mix.Escript))
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	if server != "" {
		r := serverRule(server, serverApp, phoenix, common.IsFile(args.Config, path.Join(args.Rel, runtimeConfig)))
		if old := common.ExistingRule(args.File, BinaryKind, server); old != nil {
			r.DelAttr("env")
			if config := old.Attr("runtime_config"); config != nil && old.AttrString("runtime_config") != runtimeConfig {
				r.SetAttr("runtime_config", config)
			}
		}
		common.MarkFixtureTestonly(args, r)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	return common.MergeStaleOwned(args, result, kinds, ownsNothingBut(slices.Concat(lib, tests, support)...), writtenPrograms(args.File)...)
}

func appRefs(apps ...string) []common.ImportRef {
	refs := make([]common.ImportRef, 0, len(apps))
	for _, app := range apps {
		name := common.ErlangAppImport + app
		refs = append(refs, common.ImportRef{Spec: name, Root: name, Optional: true})
	}
	return refs
}

func escriptRule(name, app, mainModule string) *rule.Rule {
	r := rule.NewRule(EscriptKind, name)
	r.SetAttr("app", ":"+app)
	r.SetAttr("main_module", mainModule)
	return r
}

func serverRule(name, app string, phoenix, configured bool) *rule.Rule {
	r := rule.NewRule(BinaryKind, name)
	r.SetAttr("app", ":"+app)
	if phoenix {
		r.SetAttr("env", map[string]string{"PHX_SERVER": "true"})
	}
	if configured {
		r.SetAttr("runtime_config", runtimeConfig)
	}
	return r
}

func servesPages(env build.Expr) bool {
	dict, ok := env.(*build.DictExpr)
	return ok && len(dict.List) == 1 && common.SameExpr(dict.List[0].Key, &build.StringExpr{Value: "PHX_SERVER"}) && common.SameExpr(dict.List[0].Value, &build.StringExpr{Value: "true"})
}

func hasOtherEscript(file *rule.File, name string) bool {
	return file != nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		return r.Kind() == EscriptKind && r.Name() != name
	})
}

func writtenPrograms(file *rule.File) []*rule.Rule {
	if file == nil {
		return nil
	}
	var written []*rule.Rule
	for _, r := range file.Rules {
		if app, ok := strings.CutSuffix(r.Name(), cliSuffix); ok && r.Kind() == EscriptKind {
			written = append(written, escriptRule(r.Name(), app, r.AttrString("main_module")))
		}
	}
	return append(written, common.WrittenServers(file, BinaryKind, func(name, app string, r *rule.Rule) *rule.Rule {
		server := serverRule(name, app, false, r.Attr("runtime_config") != nil)
		if env := r.Attr("env"); servesPages(env) {
			server.SetAttr("env", env)
		}
		return server
	})...)
}

func erlangSources(args language.GenerateArgs) ([]string, error) {
	if slices.Contains(args.RegularFiles, common.RebarConfig) || common.AppSrcFile(args.Config, args.Rel) != "" {
		return nil, nil
	}
	var out []string
	for _, dir := range []string{SrcDir, IncludeDir} {
		files, err := common.ProjectFiles(args, dir, MixFile, isErlangSource)
		if err != nil {
			return nil, err
		}
		out = append(out, files...)
	}
	return out, nil
}

func inErlangRule(owners *common.Owners) func(file string) bool {
	return func(file string) bool {
		return slices.ContainsFunc(owners.Of(file), func(owner common.Owner) bool {
			return owner.Ours() && strings.HasPrefix(owner.Kind, "erlang_")
		})
	}
}

func underTestDir(r *rule.Rule) bool {
	srcs := r.AttrStrings("srcs")
	if len(srcs) == 0 {
		return false
	}
	for _, src := range srcs {
		if !common.IsLocalPath(src) || !strings.HasPrefix(src, TestDir+"/") {
			return false
		}
	}
	return true
}

func external(root, app string, files []string) ([]common.ImportRef, []fileInfo, error) {
	needs, err := erlang.AppNeeds(root, slices.DeleteFunc(slices.Clone(files), func(file string) bool { return !isErlangSource(file) }))
	if err != nil {
		return nil, nil, err
	}
	infos := make([]fileInfo, 0, len(files))
	for _, file := range files {
		if isErlangSource(file) {
			infos = append(infos, analyzeErlang(file, needs))
			continue
		}
		content, readErr := common.ReadSource(filepath.Join(root, file))
		if readErr != nil {
			return nil, nil, readErr
		}
		infos = append(infos, analyze(content))
	}
	return importsOf(app, infos), infos, nil
}

func analyzeErlang(file string, needs map[string]bool) fileInfo {
	if path.Ext(file) == hrlExt {
		return fileInfo{refs: needs}
	}
	return fileInfo{defs: []string{erlangModuleOf(file)}, refs: needs}
}

func mixConfigFiles(args language.GenerateArgs) ([]string, error) {
	if !common.IsFile(args.Config, path.Join(args.Rel, configEntry)) {
		return nil, nil
	}
	return common.ProjectFiles(args, path.Dir(configEntry), MixFile, func(file string) bool {
		return path.Ext(file) == ".exs" && file != runtimeConfig
	})
}

func compileData(args language.GenerateArgs, lib []string, infos []fileInfo) ([]string, error) {
	data, err := common.ProjectFiles(args, LibDir, MixFile, func(file string) bool {
		return !IsLibSource(file) && !strings.HasPrefix(path.Base(file), ".")
	})
	if err != nil {
		return nil, err
	}
	for i, info := range infos {
		for _, text := range info.strings {
			for _, file := range []string{path.Join(path.Dir(lib[i]), text), path.Clean(text)} {
				if !isAppSource(file) && !strings.HasPrefix(file, "priv/") && common.OwnsFile(args, file) {
					data = append(data, file)
				}
			}
		}
	}
	slices.Sort(data)
	return slices.Compact(data), nil
}

func importsOf(app string, infos []fileInfo) []common.ImportRef {
	defs := map[string]bool{common.ErlangAppImport + app: true}
	refs := make(map[string]bool)
	for _, info := range infos {
		for _, d := range info.defs {
			defs[d] = true
		}
		for name, called := range info.refs {
			refs[name] = refs[name] || called
		}
	}
	out := make([]common.ImportRef, 0, len(refs))
	for _, name := range slices.Sorted(maps.Keys(refs)) {
		if !defs[name] {
			out = append(out, common.ImportRef{Spec: name, Root: name, Optional: !refs[name]})
		}
	}
	return out
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterDefaultSources(AppKind, []string{"lib/**/*.ex", "src/**/*.erl", "src/**/*.hrl", "include/**/*.hrl"})
}
