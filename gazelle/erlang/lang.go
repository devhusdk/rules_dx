package erlang

import (
	"fmt"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/erlang/otp"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const UnresolvedHint = "add an erlang_app that defines that module or application, or a # gazelle:resolve erlang mapping on it (for example # gazelle:resolve erlang cow_http @hex//cowlib; the application of an -include_lib is app:<name>)"

const unnamedHint = "name the handwritten erlang_app, for example after its application, so dx generate can merge into it"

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
	test := ruleKind("srcs")
	test.ResolveAttrs = map[string]bool{"deps": true}
	return map[string]rule.KindInfo{
		AppKind:     app,
		NifKind:     ruleKind("srcs", "hdrs"),
		TestKind:    test,
		EscriptKind: ruleKind("app", "headers"),
		BinaryKind:  ruleKind("app", "sys_config"),
	}
}

const writtenDepsKey = "dx_erlang_written_deps"

type writtenDeps struct {
	file        *rule.File
	deps        build.Expr
	left, needs []common.ImportRef
}

type erlangLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &erlangLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    AppKind,
		ExtraKinds:     []string{NifKind, TestKind, EscriptKind, BinaryKind},
		Kinds:          kinds(),
		DefsPackage:    "erlang:defs.bzl",
		ImportAttr:     "srcs",
		Identity:       ModuleName,
		IsImportSource: IsErlSource,
		IsStdLib:       otp.IsModule,
		External:       "hex",
		UnresolvedHint: UnresolvedHint,
		Generate:       generateRules,
	})}
}

func appImport(app string) string { return common.ErlangAppImport + app }

func appRef(app string) common.ImportRef {
	key := appImport(app)
	return common.ImportRef{Spec: key, Root: key}
}

func appName(r *rule.Rule) string {
	if name := r.AttrString("app_name"); name != "" {
		return name
	}
	return r.Name()
}

func (l *erlangLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Name() == "" {
		return nil
	}
	specs := l.SingleLang.Imports(c, r, f)
	if r.Kind() == AppKind {
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: appImport(appName(r))})
	}
	return specs
}

func (l *erlangLang) Resolve(c *config.Config, ix *resolve.RuleIndex, rc *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	l.SingleLang.Resolve(c, ix, rc, r, raw, from)
	written, ok := r.PrivateAttr(writtenDepsKey).(writtenDeps)
	if !ok {
		return
	}
	generated := r.Attr("deps")
	if generated == nil {
		generated = &build.ListExpr{}
	}
	r.SetAttr("deps", common.KeepListedExcept(from, written.file, "deps", generated, l.dropped(c, ix, written, from)))
}

func (l *erlangLang) GenerateRules(args language.GenerateArgs) language.GenerateResult {
	result := l.SingleLang.GenerateRules(args)
	for _, r := range result.Gen {
		written, ok := r.PrivateAttr(writtenDepsKey).(writtenDeps)
		if !ok {
			continue
		}
		from := label.New(args.Config.RepoName, args.Rel, r.Name())
		common.BeforeResolving(args.Config, func(ix *resolve.RuleIndex) {
			kept := common.ExprLabels(from, written.deps)
			for dep := range l.dropped(args.Config, ix, written, from) {
				delete(kept, dep)
			}
			common.RecordDeps(args.Config, from, slices.Collect(maps.Keys(kept)))
		})
	}
	return result
}

func (l *erlangLang) dropped(c *config.Config, ix *resolve.RuleIndex, written writtenDeps, from label.Label) map[label.Label]bool {
	needed, complete := l.labels(c, ix, written.needs, from)
	if !complete {
		return nil
	}
	left, _ := l.labels(c, ix, written.left, from)
	maps.DeleteFunc(left, func(dep label.Label, _ bool) bool { return needed[dep] })
	return left
}

func (l *erlangLang) labels(c *config.Config, ix *resolve.RuleIndex, refs []common.ImportRef, from label.Label) (found map[label.Label]bool, complete bool) {
	resolved := rule.NewRule(TestKind, from.Name)
	complete = true
	spec := l.ResolveSpecFor(c, resolved, from)
	spec.MarkUsed = func(string) bool { return false }
	spec.FailUnresolved = func(label.Label, string, string, string) { complete = false }
	spec.FailAmbiguous = func(label.Label, string, string) { complete = false }
	found = common.ImportedDeps(c, ix, resolved, refs, from, spec)
	return found, complete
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
		return common.IsFile(c, path.Join(dir, RebarConfig)) || common.IsErlangMkProject(c, dir)
	})
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	appSrcPath := common.AppSrcFile(args.Config, args.Rel)
	if inBuildOutput(args.Config, args.Rel) {
		return language.GenerateResult{}
	}
	rep.Adopt(adoption(args, rep))
	if appSrcPath == "" && !slices.Contains(args.RegularFiles, RebarConfig) && !common.IsErlangMkProject(args.Config, args.Rel) {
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
	if appSrcPath == "" && slices.Contains(args.RegularFiles, "Makefile") {
		makefile, err := common.ReadSource(filepath.Join(args.Dir, "Makefile"))
		if err != nil {
			return fail("read Makefile: %v", err)
		}
		meta = parseErlangMk(makefile)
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
		other := slices.DeleteFunc(slices.Clone(files), isPlaced)
		listed[dir] = append(common.Placeable(args, kinds, matching(files, isPlaced)), other...)
		sort.Strings(listed[dir])
	}
	erls := matching(listed[SrcDir], IsAppSource)
	generated := matching(listed[SrcDir], func(s string) bool {
		return strings.HasSuffix(s, ".xrl") || strings.HasSuffix(s, ".yrl")
	})
	hdrs := matching(listed[IncludeDir], IsAppHeader)
	nifSrcs := matching(listed[NifDir], IsNifSource)
	nifHdrs := matching(listed[NifDir], IsNifHeader)
	if !slices.ContainsFunc(erls, IsErlSource) {
		return mergeStale(args, language.GenerateResult{}, kinds)
	}
	if args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool { return r.Kind() == AppKind && r.Name() == "" }) {
		return fail("unnamed erlang_app; %s", unnamedHint)
	}
	appFiles := slices.Concat(erls, hdrs)
	options, err := buildMacros(args)
	if err != nil {
		return fail("%v", err)
	}
	sources := newReader(args.Dir)
	refs, _, err := sources.scanApp(appFiles, ownHeaders(appFiles), options)
	if err != nil {
		return fail("%v", err)
	}
	nifName := ""
	if len(nifSrcs) > 0 {
		nifName = meta.Name + "_nif"
		if len(refs.NifNames) == 1 {
			nifName = refs.NifNames[0]
		}
	}
	name, testName := meta.Name, meta.Name+testSuffix
	if nifName == name {
		name += appSuffix
	}
	program, err := readEscript(args, meta.Name)
	if err != nil {
		return fail("%v", err)
	}
	if program != nil && program.name == name {
		name += appSuffix
	}
	owners := common.FileOwners(args, kinds)
	names := owners.AppTargets(args.File, AppKind, meta.Name, name, erls, appName)
	testable := names
	erls, hdrs = owners.NotHeld(erls, AppKind, names...), owners.NotHeld(hdrs, AppKind, names...)
	if !slices.ContainsFunc(erls, IsErlSource) {
		names, testable = nil, ruleNames(args.File, AppKind)
	}
	appFiles = slices.Concat(erls, hdrs)
	refs, testOnly, err := sources.scanApp(appFiles, ownHeaders(appFiles), options)
	if err != nil {
		return fail("%v", err)
	}
	ownNifs := writtenNifs(args, nifSrcs, len(names) > 0)
	nifSrcs, nifHdrs = withoutHeld(owners, nifSrcs, ownNifs), withoutHeld(owners, nifHdrs, ownNifs)
	if len(nifSrcs) == 0 {
		nifName = ""
	}
	if slices.Contains(names, nifName) {
		return fail("the NIF name %q collides with the erlang_app target; rename that target and set its app_name", nifName)
	}
	var claimants []common.Claimant
	for _, app := range names {
		claimants = append(claimants, common.Claimant{Name: app, Source: args.Rel, Kind: AppKind})
	}
	if nifName != "" {
		claimants = append(claimants, common.Claimant{Name: nifName, Source: args.Rel, Kind: NifKind})
	}
	escript := program.rule(args, names, len(ownNifs) > 0 || nifName != "")
	if escript != nil {
		claimants = append(claimants, common.Claimant{Name: escript.Name(), Source: args.Rel, Kind: EscriptKind})
	}
	tests, left := eunitSources(args, owners, testName, listed[TestDir])
	testedApp := ""
	if len(tests) > 0 {
		if testedApp, err = appUnderTest(args, testName, name, testable); err != nil {
			return fail("%v", err)
		}
		claimants = append(claimants, common.Claimant{Name: testName, Source: args.Rel, Kind: TestKind})
	}
	var server *rule.Rule
	if meta.Module != "" && len(names) > 0 && program == nil {
		if server, err = generatedServer(args, names, nifName, testName); err != nil {
			return fail("%v", err)
		}
	}
	if server != nil {
		claimants = append(claimants, common.Claimant{Name: server.Name(), Source: args.Rel, Kind: BinaryKind})
	}
	if checkErr := common.CheckClaims(args.File, args.OtherGen, claimants); checkErr != nil {
		return fail("%v; rename the handwritten rule or add # gazelle:exclude for this directory", checkErr)
	}
	testHeaders := ownHeaders(slices.Concat(appFiles, listed[TestDir]))
	testOptions := options.with(testMacro, on)
	tests, err = sources.withTestHeaders(tests, testHeaders, testOptions)
	if err != nil {
		return fail("%v", err)
	}
	testRefs, err := sources.scan(tests, testHeaders, testOptions)
	if err != nil {
		return fail("%v", err)
	}
	left = slices.DeleteFunc(left, func(header string) bool { return slices.Contains(tests, header) })
	leftRefs, err := sources.scan(left, testHeaders, testOptions)
	if err != nil {
		return fail("%v", err)
	}
	defined := make(map[string]bool)
	for _, src := range erls {
		if IsErlSource(src) {
			defined[ModuleName(src)] = true
		}
	}
	for _, src := range owners.NotHeld(generated, AppKind, names...) {
		defined[strings.TrimSuffix(path.Base(src), filepath.Ext(src))] = true
	}
	var imports []common.ImportRef
	var extraApps []string
	apps := map[string]bool{}
	for _, m := range refs.Modules {
		if defined[m] {
			continue
		}
		if app, ok := otp.App(m); ok {
			apps[app] = true
			continue
		}
		imports = append(imports, common.ImportRef{Spec: m, Root: m, Optional: testOnly[m]})
	}
	appIncludes := includedApps(refs.IncludeLibs)
	for _, a := range appIncludes {
		switch {
		case otp.IsApp(a):
			apps[a] = true
		case a != meta.Name:
			imports = append(imports, appRef(a))
		}
	}
	var testImports []common.ImportRef
	for _, a := range includedApps(testRefs.IncludeLibs) {
		if !otp.IsApp(a) && a != meta.Name && !slices.Contains(appIncludes, a) {
			testImports = append(testImports, appRef(a))
		}
	}
	written := writtenDeps{file: args.File, needs: slices.Clone(testImports)}
	for _, a := range includedApps(leftRefs.IncludeLibs) {
		written.left = append(written.left, appRef(a))
	}
	for _, m := range testRefs.Modules {
		own := slices.ContainsFunc(tests, func(src string) bool { return IsErlSource(src) && ModuleName(src) == m })
		if !own && !defined[m] {
			written.needs = append(written.needs, common.ImportRef{Spec: m, Root: m})
		}
	}
	for a := range apps {
		if !implicitApp(a) {
			extraApps = append(extraApps, a)
		}
	}
	sort.Strings(extraApps)

	var result language.GenerateResult
	if nifName != "" {
		n := rule.NewRule(NifKind, nifName)
		n.SetAttr("srcs", nifSrcs)
		if len(nifHdrs) > 0 {
			n.SetAttr("hdrs", nifHdrs)
		}
		result.Gen = append(result.Gen, n)
		result.Imports = append(result.Imports, common.WrapImportSet(nil))
	}
	for _, app := range names {
		r := rule.NewRule(AppKind, app)
		r.SetAttr("srcs", erls)
		if len(hdrs) > 0 {
			r.SetAttr("hdrs", hdrs)
		}
		if app != meta.Name {
			r.SetAttr("app_name", meta.Name)
		}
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
		if nifs := slices.Clone(ownNifs); len(nifs) > 0 || nifName != "" {
			if nifName != "" {
				nifs = append(nifs, nifName)
			}
			slices.Sort(nifs)
			for i, nif := range nifs {
				nifs[i] = ":" + nif
			}
			r.SetAttr("nifs", nifs)
		}
		common.MarkFixtureTestonly(args, r)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapRefImportSet(imports))
	}
	if escript != nil {
		result.Gen = append(result.Gen, escript)
		result.Imports = append(result.Imports, common.WrapImportSet(nil))
	}
	if server != nil {
		result.Gen = append(result.Gen, server)
		result.Imports = append(result.Imports, common.WrapImportSet(nil))
	}
	if len(tests) > 0 {
		test := eunitRule(testName, testedApp, tests)
		if existing := common.ExistingRule(args.File, TestKind, testName); existing != nil && existing.Attr("deps") != nil {
			written.deps = existing.Attr("deps")
			test.SetPrivateAttr(writtenDepsKey, written)
		}
		result.Gen = append(result.Gen, test)
		result.Imports = append(result.Imports, common.WrapRefImportSet(testImports))
	}
	return mergeStale(args, result, kinds)
}

func testedBy(args language.GenerateArgs, test *rule.Rule) string {
	app, _ := common.SiblingName(args.Config, args.Rel, test.AttrString("app"))
	return app
}

func appUnderTest(args language.GenerateArgs, test, conventional string, apps []string) (string, error) {
	if existing := common.ExistingRule(args.File, TestKind, test); existing != nil {
		if app := testedBy(args, existing); slices.Contains(apps, app) {
			return app, nil
		}
	}
	switch {
	case slices.Contains(apps, conventional):
		return conventional, nil
	case len(apps) == 1:
		return apps[0], nil
	}
	return "", fmt.Errorf("%s %q can test %s, and none is named %s; set its app, or give one that name", TestKind, test, strings.Join(apps, ", "), conventional)
}

func mergeStale(args language.GenerateArgs, result language.GenerateResult, kinds map[string]rule.KindInfo) language.GenerateResult {
	gone := common.OwnsByName(args, "")
	lostApp := common.LostRule(args, kinds, IsErlSource, func(r *rule.Rule, files []string) bool {
		app := appName(r)
		return (r.Name() == app || r.Name() == app+appSuffix) && common.AllMatch(files, func(file string) bool { return IsAppSource(file) || IsAppHeader(file) })
	})
	lostNif := common.LostRule(args, kinds, IsNifSource, func(r *rule.Rule, files []string) bool {
		return namedByApp(args, r.Name()) && common.AllMatch(files, func(file string) bool { return IsNifSource(file) || IsNifHeader(file) })
	})
	lostTest := common.LostRule(args, kinds, IsEunitSource, func(r *rule.Rule, files []string) bool {
		app := common.ExistingRule(args.File, AppKind, testedBy(args, r))
		return r.Kind() == TestKind && app != nil && r.Name() == appName(app)+testSuffix &&
			common.AllMatch(files, func(file string) bool { return IsEunitSource(file) || IsTestHeader(file) })
	})
	return common.MergeStaleOwned(args, result, kinds, func(r *rule.Rule) bool {
		switch r.Kind() {
		case AppKind:
			return gone(r) || lostApp(r)
		case NifKind:
			return gone(r) || lostNif(r) || slices.ContainsFunc(result.Gen, func(gen *rule.Rule) bool {
				return gen.Kind() == NifKind && common.SameAttrs(args.File, r, gen)
			})
		case EscriptKind:
			return gone(r)
		case TestKind:
			return gone(r) || lostTest(r)
		}
		return false
	}, slices.Concat(writtenTests(args), writtenEscripts(args), writtenServers(args))...)
}

func namedByApp(args language.GenerateArgs, nif string) bool {
	return slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool {
		nifs := r.AttrStrings("nifs")
		if r.Kind() != AppKind || len(nifs) != 1 {
			return false
		}
		name, sibling := common.SiblingName(args.Config, args.Rel, nifs[0])
		return sibling && name == nif
	})
}

func existingTests(file *rule.File) []*rule.Rule {
	if file == nil {
		return nil
	}
	return slices.DeleteFunc(slices.Clone(file.Rules), func(r *rule.Rule) bool { return r.Kind() != TestKind })
}

func writtenTests(args language.GenerateArgs) []*rule.Rule {
	var written []*rule.Rule
	for _, r := range existingTests(args.File) {
		test := eunitRule(r.Name(), testedBy(args, r), r.AttrStrings("srcs"))
		if deps := r.Attr("deps"); deps != nil {
			test.SetAttr("deps", deps)
		}
		written = append(written, test)
	}
	return written
}

func eunitSources(args language.GenerateArgs, owners *common.Owners, name string, files []string) (srcs, left []string) {
	stays := staysListed(args.Rel, common.ExistingRule(args.File, TestKind, name))
	unread := owners.Unread(TestKind, name)
	for _, file := range files {
		names, unnamed := owners.Names(file, TestKind)
		mine, listed := slices.Contains(names, name), unread || unnamed || len(names) > 0
		switch {
		case mine && IsTestHeader(file) && !stays(file):
			left = append(left, file)
		case mine || !listed && IsEunitSource(file):
			srcs = append(srcs, file)
		}
	}
	if !slices.ContainsFunc(srcs, IsEunitSource) {
		return nil, nil
	}
	return srcs, left
}

func staysListed(pkg string, test *rule.Rule) func(src string) bool {
	if test == nil {
		return func(string) bool { return false }
	}
	list, literal := test.Attr("srcs").(*build.ListExpr)
	srcs := common.ListStrings(test.Attr("srcs"))
	if !literal || len(srcs) != len(list.List) || common.KeptAttr(test, "srcs") {
		return func(string) bool { return true }
	}
	return func(src string) bool {
		return slices.ContainsFunc(srcs, func(item *build.StringExpr) bool {
			name, _ := common.LocalSource(pkg, item.Value)
			return name == src && rule.ShouldKeep(item)
		})
	}
}

func eunitRule(name, app string, srcs []string) *rule.Rule {
	r := rule.NewRule(TestKind, name)
	r.SetAttr("srcs", srcs)
	r.SetAttr("app", ":"+app)
	return r
}

func includedApps(includeLibs []string) []string {
	apps := set{}
	for _, lib := range includeLibs {
		if app, _, ok := strings.Cut(lib, "/"); ok {
			apps.add(app)
		}
	}
	return apps.sorted()
}

type headerLookup func(from, include string) []string

func ownHeaders(files []string) headerLookup {
	headers, dirs := map[string]bool{}, map[string]bool{".": true}
	for _, file := range files {
		if strings.HasSuffix(file, ".hrl") {
			headers[file] = true
			dirs[path.Dir(file)] = true
		}
	}
	return func(from, include string) []string {
		if beside := path.Join(path.Dir(from), include); headers[beside] {
			return []string{beside}
		}
		var found []string
		for dir := range dirs {
			if header := path.Join(dir, include); headers[header] {
				found = append(found, header)
			}
		}
		return found
	}
}

func (r *reader) withTestHeaders(tests []string, own headerLookup, options macros) ([]string, error) {
	srcs := slices.Clone(tests)
	for i := 0; i < len(srcs); i++ {
		refs, err := r.refs(srcs[i], own, options)
		if err != nil {
			return nil, err
		}
		for _, include := range slices.Concat(refs.Includes, refs.IncludeLibs) {
			for _, header := range own(srcs[i], include) {
				if IsTestHeader(header) && !slices.Contains(srcs, header) {
					srcs = append(srcs, header)
				}
			}
		}
	}
	slices.Sort(srcs)
	return srcs, nil
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterDefaultSources(AppKind, []string{"src/**/*.erl", "src/**/*.hrl", "include/**/*.hrl"}, "beam_files")
}

func implicitApp(app string) bool { return app == "kernel" || app == "stdlib" || app == "erts" }
