package erlang

import (
	"io/fs"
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

const UnresolvedHint = "add an erlang_app that defines that module, a # gazelle:resolve erlang mapping on the module (for example # gazelle:resolve erlang thoas @erlang_app_thoas//:erlang_app) or a dx_ignore_import"

const unnamedHint = "name the handwritten erlang_app, for example name = \"erlang_app\", so dx generate can merge into it"

func ruleKind(mergeable ...string) rule.KindInfo {
	merge := map[string]bool{}
	for _, a := range mergeable {
		merge[a] = true
	}
	return rule.KindInfo{NonEmptyAttrs: map[string]bool{"srcs": true}, MergeableAttrs: merge}
}

func kinds() map[string]rule.KindInfo {
	app := ruleKind("srcs", "hdrs", "deps", "nifs", "extra_apps")
	app.ResolveAttrs = map[string]bool{"deps": true}
	return map[string]rule.KindInfo{
		AppKind:      app,
		NifKind:      ruleKind("srcs", "hdrs"),
		TestAppKind:  {MergeableAttrs: map[string]bool{"app_name": true, "app_version": true}},
		OptsKind:     {MergeableAttrs: map[string]bool{"values": true}},
		BytecodeKind: ruleKind("srcs", "outs", "erlc_opts", "deps"),
		EunitKind:    {MergeableAttrs: map[string]bool{"compiled_suites": true, "target": true}},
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
		UnresolvedHint: UnresolvedHint,
		Generate:       generateRules,
	})}
}

// appImport is the index key an erlang_app's app_name is published under, so
// -include_lib("app/include/x.hrl") resolves to it. Module names are atoms,
// which cannot contain ':', so the two key spaces never collide.
func appImport(app string) string { return "app:" + app }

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

func listSources(root, dir string, keep func(string) bool) ([]string, error) {
	base := filepath.Join(root, dir)
	if _, err := os.Stat(base); err != nil {
		return nil, nil
	}
	walk, err := filepath.EvalSymlinks(base)
	if err != nil {
		return nil, err
	}
	var out []string
	err = filepath.WalkDir(walk, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			if p != walk {
				if _, err := os.Stat(filepath.Join(p, RebarConfig)); err == nil {
					return filepath.SkipDir
				}
				if hasBuildFile(p) {
					return filepath.SkipDir
				}
			}
			return nil
		}
		under, err := filepath.Rel(walk, p)
		if err != nil {
			return err
		}
		rel := filepath.ToSlash(filepath.Join(dir, under))
		if keep(rel) {
			out = append(out, rel)
		}
		return nil
	})
	sort.Strings(out)
	return out, err
}

func hasBuildFile(dir string) bool {
	for _, n := range []string{"BUILD", "BUILD.bazel"} {
		if _, err := os.Stat(filepath.Join(dir, n)); err == nil {
			return true
		}
	}
	return false
}

var buildOutputDirs = []string{"deps", "_build"}

func inBuildOutput(root, rel string) bool {
	parts := strings.Split(rel, "/")
	for i, part := range parts {
		if rel == "" || !slices.Contains(buildOutputDirs, part) {
			continue
		}
		parent := filepath.Join(append([]string{root}, parts[:i]...)...)
		if _, err := os.Stat(filepath.Join(parent, RebarConfig)); err == nil {
			return true
		}
	}
	return false
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	appSrcPath := common.AppSrcFile(args.Dir)
	if (appSrcPath == "" && !slices.Contains(args.RegularFiles, RebarConfig)) || inBuildOutput(args.Config.RepoRoot, args.Rel) {
		return language.GenerateResult{}
	}
	fail := func(format string, a ...any) language.GenerateResult {
		rep.Fail(common.InPackage(args.Rel), "erlang: %s: "+format, append([]any{args.Rel}, a...)...)
		return language.GenerateResult{}
	}
	var meta AppSrc
	if appSrcPath != "" {
		content, err := common.ReadSource(appSrcPath)
		if err != nil {
			return fail("read %s: %v", filepath.Base(appSrcPath), err)
		}
		meta = ParseAppSrc(content)
	}
	if meta.Name == "" && appSrcPath != "" {
		meta.Name = strings.TrimSuffix(filepath.Base(appSrcPath), ".app.src")
	}
	if meta.Name == "" {
		meta.Name = filepath.Base(args.Dir)
		if args.Rel == "" {
			meta.Name = common.RootTargetName(args.Config.RepoName)
		}
	}
	erls, err := listSources(args.Dir, SrcDir, func(s string) bool { return IsAppSource(s) })
	if err != nil {
		return fail("%v", err)
	}
	hdrs, err := listSources(args.Dir, IncludeDir, IsAppHeader)
	if err != nil {
		return fail("%v", err)
	}
	nifSrcs, err := listSources(args.Dir, NifDir, IsNifSource)
	if err != nil {
		return fail("%v", err)
	}
	eunits, err := listSources(args.Dir, TestDir, IsEunitSource)
	if err != nil {
		return fail("%v", err)
	}
	nifHdrs, err := listSources(args.Dir, NifDir, IsNifHeader)
	if err != nil {
		return fail("%v", err)
	}
	generated, err := listSources(args.Dir, SrcDir, func(s string) bool {
		return isLocal(s) && (strings.HasSuffix(s, ".xrl") || strings.HasSuffix(s, ".yrl"))
	})
	if err != nil {
		return fail("%v", err)
	}
	if !slices.ContainsFunc(erls, IsErlSource) {
		return common.MergeStaleOwned(args.File, language.GenerateResult{}, kinds, func(r *rule.Rule) bool { return Owns(r, meta.Name) })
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
	if err := common.CheckClaims(args.File, args.OtherGen, claimants); err != nil {
		return fail("%v; rename the handwritten rule or add # gazelle:exclude for this directory", err)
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
			// The headers of another app reach erlc only through a dep on its
			// erlang_app. An app nothing indexes or maps (# gazelle:resolve
			// erlang app:<name> <label>) stays optional, as before.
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
	if common.FixtureTestonly(args.Config, args.Rel) {
		r.SetAttr("testonly", true)
	}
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
		for _, t := range eunitRules(meta, name, eunits) {
			result.Gen = append(result.Gen, t)
			result.Imports = append(result.Imports, common.WrapImportSet(nil))
		}
	}
	return common.MergeStaleOwned(args.File, result, kinds, func(r *rule.Rule) bool { return Owns(r, meta.Name) })
}

var testErlcOpts = []string{"+deterministic", "+debug_info", "+warn_export_vars", "+warn_shadow_vars", "+warn_obsolete_guard", "-DTEST=1"}

func eunitRules(meta AppSrc, app string, tests []string) []*rule.Rule {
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
