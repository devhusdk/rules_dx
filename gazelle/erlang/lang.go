package erlang

import (
	"errors"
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

const UnresolvedHint = "add an erlang_app that defines that module, a # gazelle:resolve erlang mapping on the module (for example # gazelle:resolve erlang cow_http @hex//cowlib) or a dx_ignore_import"

const unnamedHint = "name the handwritten erlang_app, for example name = \"erlang_app\", so dx generate can merge into it"

func ruleKind(nonEmpty string, mergeable ...string) rule.KindInfo {
	merge := map[string]bool{nonEmpty: true}
	for _, a := range mergeable {
		merge[a] = true
	}
	return rule.KindInfo{NonEmptyAttrs: map[string]bool{nonEmpty: true}, MergeableAttrs: merge}
}

func kinds() map[string]rule.KindInfo {
	app := ruleKind("srcs", "hdrs", "deps", "nifs", "extra_apps")
	app.ResolveAttrs = map[string]bool{"deps": true}
	return map[string]rule.KindInfo{
		AppKind:      app,
		NifKind:      ruleKind("srcs", "hdrs"),
		TestAppKind:  ruleKind("app_name", "app_version"),
		OptsKind:     ruleKind("values"),
		BytecodeKind: ruleKind("srcs", "outs", "erlc_opts", "deps"),
		EunitKind:    ruleKind("compiled_suites", "target"),
	}
}

type erlangLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &erlangLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    AppKind,
		ExtraKinds:     []string{NifKind, TestAppKind, OptsKind, BytecodeKind, EunitKind},
		Kinds:          kinds(),
		DefsPackage:    "erlang:defs.bzl",
		ImportAttr:     "srcs",
		Identity:       ModuleName,
		IsImportSource: IsErlSource,
		IsStdLib:       IsStdLib,
		External:       "hex",
		UnresolvedHint: UnresolvedHint,
		Generate:       generateRules,
	})}
}

func appImport(app string) string { return common.ErlangAppImport + app }

func (l *erlangLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Name() == "" {
		return nil
	}
	specs := l.SingleLang.Imports(c, r, f)
	if app := r.AttrString("app_name"); r.Kind() == AppKind && app != "" {
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: appImport(app)})
	}
	return specs
}

func matching(files []string, keep func(string) bool) []string {
	var out []string
	for _, f := range files {
		if keep(f) {
			out = append(out, f)
		}
	}
	return out
}

func inBuildOutput(c *config.Config, rel string) bool {
	return common.InsideProject(rel, []string{"deps", "_build"}, func(dir string) bool {
		return common.IsFile(c, path.Join(dir, RebarConfig))
	})
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	appSrcPath := common.AppSrcFile(args.Config, args.Rel)
	if inBuildOutput(args.Config, args.Rel) {
		return language.GenerateResult{}
	}
	if appSrcPath == "" && !slices.Contains(args.RegularFiles, RebarConfig) {
		return mergeStale(args, language.GenerateResult{}, kinds)
	}
	fail := func(format string, a ...any) language.GenerateResult {
		rep.Fail(common.InPackage(args.Rel), "erlang: %s: "+format, append([]any{args.Rel}, a...)...)
		return language.GenerateResult{}
	}
	var meta AppSrc
	if appSrcPath != "" {
		content, err := common.ReadSource(filepath.Join(args.Config.RepoRoot, filepath.FromSlash(appSrcPath)))
		if err != nil {
			return fail("read %s: %v", path.Base(appSrcPath), err)
		}
		meta = ParseAppSrc(content)
	}
	if meta.Name == "" && appSrcPath != "" {
		meta.Name = strings.TrimSuffix(path.Base(appSrcPath), ".app.src")
	}
	if meta.Name == "" {
		meta.Name = filepath.Base(args.Dir)
		if args.Rel == "" {
			meta.Name = common.RootTargetName(args.Config.RepoName)
		}
	}
	listed := make(map[string][]string, 4)
	for _, dir := range []string{SrcDir, IncludeDir, NifDir, TestDir} {
		files, err := common.ProjectFiles(args, dir, RebarConfig, common.IsLocalPath)
		if err != nil {
			return fail("%v", err)
		}
		listed[dir] = files
	}
	erls := matching(listed[SrcDir], IsAppSource)
	generated := matching(listed[SrcDir], func(s string) bool {
		return strings.HasSuffix(s, ".xrl") || strings.HasSuffix(s, ".yrl")
	})
	hdrs := matching(listed[IncludeDir], IsAppHeader)
	nifSrcs := matching(listed[NifDir], IsNifSource)
	nifHdrs := matching(listed[NifDir], IsNifHeader)
	eunits := matching(listed[TestDir], IsEunitSource)
	if !slices.ContainsFunc(erls, IsErlSource) {
		return mergeStale(args, language.GenerateResult{}, kinds)
	}
	name := AppTarget
	if args.File != nil {
		for _, r := range args.File.Rules {
			if r.Kind() != AppKind {
				continue
			}
			if r.Name() == "" {
				return fail("unnamed erlang_app; %s", unnamedHint)
			}
			if r.AttrString("app_name") == meta.Name {
				name = r.Name()
			}
		}
	}
	refs, err := scan(args.Dir, append(append([]string{}, erls...), hdrs...))
	if err != nil {
		return fail("%v", err)
	}
	nifName := ""
	if len(nifSrcs) > 0 {
		nifName = meta.Name + "_nif"
		if len(refs.NifNames) == 1 {
			nifName = refs.NifNames[0]
		}
		if nifName == name {
			return fail("the NIF name %q collides with the erlang_app target; rename the NIF library", nifName)
		}
	}
	claimants := []common.Claimant{{Name: name, Source: args.Rel, Kind: AppKind}}
	if nifName != "" {
		claimants = append(claimants, common.Claimant{Name: nifName, Source: args.Rel, Kind: NifKind})
	}
	if checkErr := common.CheckClaims(args.File, args.OtherGen, claimants); checkErr != nil {
		return fail("%v; rename the handwritten rule or add # gazelle:exclude for this directory", checkErr)
	}
	defined := make(map[string]bool)
	for _, src := range erls {
		if IsErlSource(src) {
			defined[ModuleName(src)] = true
		}
	}
	for _, src := range generated {
		defined[strings.TrimSuffix(path.Base(src), filepath.Ext(src))] = true
	}
	var imports []common.ImportRef
	var extraApps []string
	apps := map[string]bool{}
	for _, m := range refs.Modules {
		if defined[m] {
			continue
		}
		if app, ok := OTPApp(m); ok {
			apps[app] = true
			continue
		}
		imports = append(imports, common.ImportRef{Spec: m, Root: m})
	}
	for _, a := range refs.Apps {
		switch {
		case IsOTPApp(a):
			apps[a] = true
		case a != meta.Name:
			key := appImport(a)
			imports = append(imports, common.ImportRef{Spec: key, Root: key, Optional: true})
		}
	}
	for a := range apps {
		if !implicitApp(a) {
			extraApps = append(extraApps, a)
		}
	}
	sort.Strings(extraApps)

	var result language.GenerateResult
	r := rule.NewRule(AppKind, name)
	r.SetAttr("srcs", erls)
	if len(hdrs) > 0 {
		r.SetAttr("hdrs", hdrs)
	}
	r.SetAttr("app_name", meta.Name)
	if meta.Version != "" {
		r.SetAttr("app_version", meta.Version)
	}
	if meta.Description != "" {
		r.SetAttr("app_description", meta.Description)
	}
	if meta.Module != "" {
		r.SetAttr("app_module", meta.Module)
	}
	if len(extraApps) > 0 {
		r.SetAttr("extra_apps", extraApps)
	}
	if nifName != "" {
		r.SetAttr("nifs", []string{":" + nifName})
	}
	common.MarkFixtureTestonly(args, r)
	if nifName != "" {
		n := rule.NewRule(NifKind, nifName)
		n.SetAttr("srcs", nifSrcs)
		if len(nifHdrs) > 0 {
			n.SetAttr("hdrs", nifHdrs)
		}
		result.Gen = append(result.Gen, n)
		result.Imports = append(result.Imports, common.WrapImportSet(nil))
	}
	result.Gen = append(result.Gen, r)
	result.Imports = append(result.Imports, common.WrapRefImportSet(imports))
	if len(eunits) > 0 {
		for _, t := range eunitRules(meta, eunits) {
			result.Gen = append(result.Gen, t)
			result.Imports = append(result.Imports, common.WrapImportSet(nil))
		}
	}
	return mergeStale(args, result, kinds)
}

func mergeStale(args language.GenerateArgs, result language.GenerateResult, kinds map[string]rule.KindInfo) language.GenerateResult {
	gone, written := common.OwnsByName(args, ""), writtenTests(args.File)
	lostApp := common.LostRule(args, kinds, IsErlSource, func(r *rule.Rule, files []string) bool {
		return r.Name() == AppTarget && common.AllMatch(files, func(file string) bool { return IsAppSource(file) || IsAppHeader(file) })
	})
	lostNif := common.LostRule(args, kinds, IsNifSource, func(r *rule.Rule, files []string) bool {
		return namedByApp(args.File, r.Name()) && common.AllMatch(files, func(file string) bool { return IsNifSource(file) || IsNifHeader(file) })
	})
	return common.MergeStaleOwned(args, result, kinds, func(r *rule.Rule) bool {
		switch r.Kind() {
		case AppKind:
			return gone(r) || lostApp(r)
		case NifKind:
			return gone(r) || lostNif(r) || slices.ContainsFunc(result.Gen, func(gen *rule.Rule) bool {
				return gen.Kind() == NifKind && common.SameAttrs(args.File, r, gen)
			})
		case TestAppKind, BytecodeKind:
			return (gone(r) || r.Kind() == TestAppKind && !compilesApp(args)) && slices.ContainsFunc(written, func(want *rule.Rule) bool {
				return want.Kind() == r.Kind() && want.Name() == r.Name() && common.SameAttrs(args.File, r, want)
			})
		}
		return false
	}, written...)
}

func namedByApp(file *rule.File, nif string) bool {
	return slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		return r.Kind() == AppKind && slices.Equal(r.AttrStrings("nifs"), []string{":" + nif})
	})
}

func writtenTests(file *rule.File) []*rule.Rule {
	app := common.ExistingRule(file, TestAppKind, TestAppTarget)
	if app == nil {
		return nil
	}
	var tests []string
	if code := common.ExistingRule(file, BytecodeKind, TestModules); code != nil {
		tests = code.AttrStrings("srcs")
	}
	return eunitRules(AppSrc{Name: app.AttrString("app_name"), Version: app.AttrString("app_version")}, tests)
}

var errCompiles = errors.New("compiles")

func compilesApp(args language.GenerateArgs) bool {
	return common.WalkFollow(os.DirFS(args.Dir), SrcDir, func(name string, _ bool) error {
		if IsErlSource(name) {
			return errCompiles
		}
		return nil
	}) != nil
}

var testErlcOpts = []string{"+deterministic", "+debug_info", "+warn_export_vars", "+warn_shadow_vars", "+warn_obsolete_guard", "-DTEST=1"}

func eunitRules(meta AppSrc, tests []string) []*rule.Rule {
	testApp := rule.NewRule(TestAppKind, TestAppTarget)
	testApp.SetAttr("app_name", meta.Name)
	if meta.Version != "" {
		testApp.SetAttr("app_version", meta.Version)
	}
	opts := rule.NewRule(OptsKind, TestOptsTarget)
	opts.SetAttr("values", testErlcOpts)
	outs := make([]string, len(tests))
	for i, t := range tests {
		outs[i] = strings.TrimSuffix(t, ".erl") + ".beam"
	}
	code := rule.NewRule(BytecodeKind, TestModules)
	code.SetAttr("testonly", true)
	code.SetAttr("srcs", tests)
	code.SetAttr("outs", outs)
	code.SetAttr("erlc_opts", ":"+TestOptsTarget)
	code.SetAttr("deps", []string{":" + TestAppTarget})
	run := rule.NewRule(EunitKind, meta.Name+"_test")
	run.SetAttr("size", "small")
	run.SetAttr("compiled_suites", []string{":" + TestModules})
	run.SetAttr("target", ":"+TestAppTarget)
	return []*rule.Rule{testApp, opts, code, run}
}

func scan(root string, files []string) (Refs, error) {
	var out Refs
	for _, file := range files {
		content, err := common.ReadSource(filepath.Join(root, file))
		if err != nil {
			return Refs{}, err
		}
		refs := ParseRefs(content)
		out.Modules = append(out.Modules, refs.Modules...)
		out.Apps = append(out.Apps, refs.Apps...)
		out.NifNames = append(out.NifNames, refs.NifNames...)
	}
	for _, list := range []*[]string{&out.Modules, &out.Apps, &out.NifNames} {
		sort.Strings(*list)
		*list = slices.Compact(*list)
	}
	return out, nil
}

func init() { common.RegisterLanguage(NewLanguage) }
