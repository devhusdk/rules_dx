package common

import (
	"context"
	"flag"
	"fmt"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const rulesDxModule = "rules_dx"

type ImportSet struct {
	ImportScope

	Names     []string
	Optional  bool
	Projects  []string
	Runtime   []string
	Qualified []string
	Web       bool
	Packages  []string
	Nearby    []string
	Linked    []linkedProject
}

func WrapImportSet(names []string) any { return ImportSet{Names: names} }

func UnwrapImportSet(raw any) ([]string, bool) {
	set, ok := raw.(ImportSet)
	if !ok {
		return nil, false
	}
	return set.Names, true
}

type RefImportSet struct {
	Refs []ImportRef
}

func WrapRefImportSet(refs []ImportRef) any { return RefImportSet{Refs: refs} }

func UnwrapRefImportSet(raw any) ([]ImportRef, bool) {
	set, ok := raw.(RefImportSet)
	if !ok {
		return nil, false
	}
	return set.Refs, true
}

func (s RefImportSet) Roots() []string { return RefRoots(s.Refs) }

type GenerateFunc func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult

type ResolveFunc func(c *config.Config, ix *resolve.RuleIndex, rc *repo.RemoteCache, r *rule.Rule, raw any, from label.Label)

type SingleLangSpec struct {
	LanguageName        string
	DisplayName         string
	NpmPackageKind      string
	LibraryKind         string
	ExtraKinds          []string
	Kinds               map[string]rule.KindInfo
	DefsPackage         string
	ImportAttr          string
	Identity            func(name string) string
	PathIdentity        bool
	IsImportSource      func(name string) bool
	IsTestSource        func(name string) bool
	SharedTests         bool
	Places              func(name string) bool
	IsStdLib            func(name string) bool
	ShadowsStdLib       bool
	Provided            func(c *config.Config, r *rule.Rule, name string) bool
	UnresolvedHint      string
	MissingExternalHint func(c *config.Config, pkg, name string) string
	LocalHint           func(c *config.Config, pkg, name string) string
	QualifiedIDs        func(path string) ([]string, error)
	Candidates          func(name string) []string
	RunnerPackages      map[string]string
	SharedNames         bool
	OneProvider         bool
	LockedPrefixes      bool
	OwnPackageFirst     bool
	PrefersProject      bool
	StdLibKind          func(name, kind string) bool
	Peers               []string
	ProvidedBy          []string
	CompileDeps         []string
	Associates          bool
	DefaultImport       func(name string) string
	Companions          func(c *config.Config, names []string) []string
	SourceSets          SourceSetPicker
	Lookups             func(pkg, name string) []string
	Groups              func(ix *resolve.RuleIndex, dep label.Label) []label.Label
	UnnamedKinds        []string
	DerivesNativeDeps   bool
	Derives             func(c *config.Config, dep label.Label) bool
	ForeignKinds        []string
	WellKnown           func(c *config.Config, names []string) map[string]string
	Find                func(c *config.Config, ix *resolve.RuleIndex, ref ImportRef) JSLookup
	Generate            GenerateFunc
	Resolve             ResolveFunc

	KindDefs       map[string]string
	IndexKinds     []string
	ProgramKind    string
	IsIndexSource  func(name string) bool
	CompilesSource func(name string) bool
	Directives     []string
	External       string
	AnyHubKinds    []string
	LowerObjects   bool
	Source         func(path string) ([]string, SourceAPI, error)
	PackageClass   func(name string) string
	ConfigureExt   func(c *config.Config, rel string, f *rule.File, rep Reporter)
}

type SingleLang struct {
	language.BaseLang
	spec       SingleLangSpec
	errors     []GenerationError
	generating PackageRef
	ignores    []*IgnoreEntry
	generated  GeneratedRels
	exposed    exposedAPI
	uses       map[string]map[string]map[string]bool
	adoptions  []Adoption
	provided   map[label.Label][]string
}

func NewSingleLang(spec SingleLangSpec) *SingleLang { return &SingleLang{spec: spec} }

func (l *SingleLang) Before(context.Context) {
	l.errors = nil
	l.ignores = nil
	l.generated.Reset()
	l.exposed = nil
	l.uses = nil
	l.provided = nil
	Errors.Reset()
}

func (l *SingleLang) DoneGeneratingRules() {}

func (l *SingleLang) RegisterFlags(*flag.FlagSet, string, *config.Config) {}

func (l *SingleLang) CheckFlags(fs *flag.FlagSet, c *config.Config) error {
	l.generated.ReadFlags(fs)
	CacheDirs(c)
	return nil
}

func (l *SingleLang) KnownDirectives() []string {
	known := []string{"dx_ignore_import"}
	if l.spec.External != "" {
		known = append(known, ExternalDirective)
	}
	return append(known, l.spec.Directives...)
}

func (l *SingleLang) Configure(c *config.Config, rel string, f *rule.File) {
	ConfigureExcludes(c, rel, f)
	ConfigureBuildGraph(c, rel, f)
	declared, errs := DeclaredIgnores(l.spec.LanguageName, rel, f)
	for _, msg := range errs {
		l.fail(InPackage(rel), "%s", msg)
	}
	l.ignores = append(l.ignores, declared...)
	c.Exts[l.spec.LanguageName] = &IgnoreConfig{Ignores: MergeIgnores(InheritedIgnores(c, l.spec.LanguageName), declared)}
	if l.spec.External != "" {
		for _, failure := range ConfigureExternal(c, rel, f) {
			l.fail(failure.Package, "%s", failure.Message)
		}
	}
	if l.spec.ConfigureExt != nil {
		defer UnmapMacros(c, f, l.spec.Kinds)()
		l.spec.ConfigureExt(c, rel, f, l)
	}
}

func (l *SingleLang) fail(pkg PackageRef, format string, args ...any) {
	l.errors = append(l.errors, GenerationError{Language: l.spec.LanguageName, Package: pkg, Generating: l.generating, Message: fmt.Sprintf(format, args...)})
}

func (l *SingleLang) AfterResolvingDeps(context.Context) {
	l.errors = append(l.errors, StaleIgnores(l.spec.LanguageName, l.ignores, l.generated)...)
	Errors.Add(l.errors...)
}

func (l *SingleLang) Name() string { return l.spec.LanguageName }

func (l *SingleLang) Kinds() map[string]rule.KindInfo { return l.spec.Kinds }

func (l *SingleLang) Loads() []rule.LoadInfo {
	return l.loads(func(module string) string { return module })
}

func (l *SingleLang) ApparentLoads(moduleToApparentName func(string) string) []rule.LoadInfo {
	return l.loads(func(module string) string {
		if name := moduleToApparentName(module); name != "" {
			return name
		}
		return module
	})
}

func RulesDxLabel(c *config.Config, pkg, name string) label.Label {
	return ModuleLabel(c, rulesDxModule, pkg, name)
}

func ModuleLabel(c *config.Config, module, pkg, name string) label.Label {
	if c.ModuleToApparentName != nil {
		if repo := c.ModuleToApparentName(module); repo != "" {
			return label.New(repo, pkg, name)
		}
	}
	return label.New(module, pkg, name)
}

func loadLabel(defs string, apparentName func(string) string) string {
	if module, rest, ok := strings.Cut(strings.TrimPrefix(defs, "@"), "//"); ok && strings.HasPrefix(defs, "@") {
		return "@" + apparentName(module) + "//" + rest
	}
	return "@" + apparentName(rulesDxModule) + "//" + defs
}

func (l *SingleLang) loads(apparentName func(string) string) []rule.LoadInfo {
	bySymbols := map[string][]string{}
	for _, kind := range append([]string{l.spec.LibraryKind}, l.spec.ExtraKinds...) {
		pkg := l.spec.DefsPackage
		if p, ok := l.spec.KindDefs[kind]; ok {
			pkg = p
		}
		bySymbols[pkg] = append(bySymbols[pkg], kind)
	}
	pkgs := make([]string, 0, len(bySymbols))
	for pkg := range bySymbols {
		if pkg != l.spec.DefsPackage {
			pkgs = append(pkgs, pkg)
		}
	}
	sort.Strings(pkgs)
	pkgs = append([]string{l.spec.DefsPackage}, pkgs...)
	var loads []rule.LoadInfo
	for _, pkg := range pkgs {
		if symbols := bySymbols[pkg]; len(symbols) > 0 {
			loads = append(loads, rule.LoadInfo{Name: loadLabel(pkg, apparentName), Symbols: symbols})
		}
	}
	return loads
}

func (l *SingleLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	specs := l.sourceImports(c, r, f)
	if l.spec.NpmPackageKind != "" && f != nil {
		specs = append(specs, npmMemberSpecs(c, r, f.Pkg)...)
	}
	return specs
}

func (l *SingleLang) sourceImports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	program := f != nil && r.Kind() == l.spec.ProgramKind
	wholeProject := program && programProject(c, f.Pkg)
	if program && !wholeProject {
		return []resolve.ImportSpec{l.programImport(f.Pkg)}
	}
	if !wholeProject && r.Kind() != l.spec.LibraryKind && !slices.Contains(l.spec.IndexKinds, r.Kind()) {
		return nil
	}
	isSource := l.spec.IsImportSource
	if l.spec.CompilesSource != nil {
		isSource = l.spec.CompilesSource
	}
	if !wholeProject && r.Kind() != l.spec.LibraryKind && l.spec.IsIndexSource != nil {
		isSource = l.spec.IsIndexSource
	}
	var specs []resolve.ImportSpec
	if wholeProject {
		specs = append(specs, l.programImport(f.Pkg))
	}
	seen := make(map[string]bool)
	packages := make(map[string]bool)
	add := func(imp string) {
		if !seen[imp] {
			seen[imp] = true
			specs = append(specs, resolve.ImportSpec{Lang: l.spec.LanguageName, Imp: imp})
		}
	}
	defaults := defaultFiles(f, r.Kind(), func(attr string) bool { return r.Attr(attr) != nil })
	for _, src := range append(LocalSources(f, r, l.spec.ImportAttr), defaults...) {
		if f != nil && l.spec.ProgramKind != "" && path.Ext(src) == razorExt {
			namespace, unread, err := razorNamespace(filepath.Dir(f.Path), src, r)
			if err != nil {
				l.FailRead(f.Pkg, unread, err)
			}
			add(namespace)
		}
		if !isSource(src) {
			continue
		}
		if l.spec.IsTestSource != nil && l.spec.IsTestSource(src) && (!l.spec.SharedTests || strings.HasSuffix(r.Kind(), "_test")) {
			continue
		}
		if l.spec.Identity != nil {
			imp := l.spec.Identity(src)
			if l.spec.PathIdentity && f != nil {
				imp = ModuleIdentity(f.Pkg, imp)
			}
			add(imp)
		}
		if f == nil {
			continue
		}
		index := l.spec.QualifiedIDs
		if l.spec.Source != nil {
			index = l.indexSource
		}
		if index == nil {
			continue
		}
		ids, err := index(filepath.Join(filepath.Dir(f.Path), src))
		if err != nil {
			l.FailRead(f.Pkg, src, err)
		}
		for _, id := range ids {
			add(id)
		}
		if len(ids) > 0 {
			packages[ids[0]] = true
		}
	}
	if f != nil && l.spec.Source != nil {
		for _, src := range ExprSources(f, r.Attr(l.spec.ImportAttr)) {
			file, ok := foreignFile(src)
			if !ok || !isSource(file) {
				continue
			}
			ids, err := l.indexSource(filepath.Join(c.RepoRoot, filepath.FromSlash(file)))
			if err != nil {
				l.FailRead(f.Pkg, src, err)
			}
			for _, id := range ids {
				add(id)
			}
		}
	}
	if l.spec.PackageClass != nil && f != nil && len(packages) == 1 {
		for name := range packages {
			for _, src := range GeneratedSources(f, r, l.spec.ImportAttr) {
				if isSource(src) {
					add(name + "." + l.spec.PackageClass(src))
				}
			}
		}
	}
	return l.Indexed(r, f, append(specs, webFiles(r, f)...))
}

func (*SingleLang) Embeds(*rule.Rule, label.Label) []label.Label { return nil }

func (l *SingleLang) GenerateRules(args language.GenerateArgs) language.GenerateResult {
	l.generated.Add(args.Rel)
	return l.generate(args, l.spec.Generate, l)
}

func (l *SingleLang) Finish(args language.GenerateArgs, finish GenerateFunc) (language.GenerateResult, []GenerationError) {
	rep := NewSingleLang(l.spec)
	result := l.generate(args, finish, rep)
	return result, rep.errors
}

func (l *SingleLang) generate(args language.GenerateArgs, generate GenerateFunc, rep *SingleLang) language.GenerateResult {
	defer OriginalKinds(args, l.spec.Kinds)()
	rep.generating = InPackage(args.Rel)
	defer func() { rep.generating = UnknownPackage }()
	if args.File == nil {
		if owner, ok := AncestorOwner(args.Config, args.Rel); ok {
			var unreported discardReporter
			if len(generate(args, l.spec.Kinds, &unreported).Gen) > 0 || unreported.failed {
				NoticeAncestorOwned(args.Rel, owner)
			}
			return language.GenerateResult{}
		}
	}
	args.RegularFiles = l.placeable(args)
	rep.adoptions = nil
	result := dropKept(args.File, generate(args, l.spec.Kinds, packageReporter{SingleLang: rep, before: len(rep.errors)}))
	result = WithoutMacroNames(args, l.spec.LanguageName, WithoutBuiltByMacro(args, l.spec.Kinds, result))
	keepGeneratedSources(args, l.spec.Kinds, result.Gen)
	keepWrittenDeps(args, result.Gen)
	rememberDepended(args, l.spec.Kinds, result.Gen)
	if l.spec.Associates {
		rememberAssociable(args, result.Gen)
	}
	forgetRegenerated(args, l.spec.Kinds, result.Gen)
	markComputed(args, l.spec.Kinds, result.Gen)
	if ShouldSetVisibility(args) {
		for _, r := range result.Gen {
			if (r.Kind() == l.spec.LibraryKind || slices.Contains(l.spec.IndexKinds, r.Kind())) && r.Attr("visibility") == nil {
				r.SetAttr("visibility", []string{"//visibility:public"})
			}
		}
	}
	return rep.adoptWritten(args, result)
}

func (l *SingleLang) places(name string) bool {
	if l.spec.Places != nil {
		return l.spec.Places(name)
	}
	return l.spec.IsImportSource != nil && l.spec.IsImportSource(name) || l.spec.IsTestSource != nil && l.spec.IsTestSource(name)
}

func PlacedByOthers(languageName string) func(name string) bool {
	var others []func(name string) bool
	for _, lang := range RegisteredLanguages() {
		if other, ok := lang.(interface{ places(name string) bool }); ok && lang.Name() != languageName {
			others = append(others, other.places)
		}
	}
	return func(name string) bool {
		return slices.ContainsFunc(others, func(places func(name string) bool) bool { return places(name) })
	}
}

func (l *SingleLang) placeable(args language.GenerateArgs) []string {
	placed := slices.DeleteFunc(slices.Clone(args.RegularFiles), func(name string) bool { return !l.places(name) })
	left := Placeable(args, l.spec.Kinds, placed)
	return slices.DeleteFunc(slices.Clone(args.RegularFiles), func(name string) bool {
		return l.places(name) && !slices.Contains(left, name)
	})
}

type packageReporter struct {
	*SingleLang
	before int
}

func (p packageReporter) Failed() bool { return len(p.errors) > p.before }

type discardReporter struct{ failed bool }

func (d *discardReporter) Fail(PackageRef, string, ...any) { d.failed = true }

func (d *discardReporter) Failed() bool { return d.failed }

func ShouldSetVisibility(args language.GenerateArgs) bool {
	if args.File != nil && args.File.HasDefaultVisibility() {
		return false
	}
	for _, r := range args.OtherGen {
		if r.Kind() == "package" && r.Attr("default_visibility") != nil {
			return false
		}
	}
	return args.Config == nil || !repoDefaultVisibility(args.Config)
}

func (l *SingleLang) Fail(pkg PackageRef, format string, args ...any) {
	l.fail(pkg, format, args...)
}

func (l *SingleLang) FailRead(pkg, file string, err error) {
	FailRead(l.fail, l.spec.LanguageName, pkg, file, err)
}

func (l *SingleLang) Failed() bool { return FailedIn(l.errors, l.generating) }

func (l *SingleLang) Errors() []string { return Messages(l.errors) }

func (l *SingleLang) programImport(dir string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: l.spec.LanguageName, Imp: "program:" + dir}
}

func (l *SingleLang) linkedLibraries(c *config.Config, ix *resolve.RuleIndex, linked []linkedProject, from label.Label) []string {
	var out []string
	for _, project := range linked {
		imports := []resolve.ImportSpec{l.programImport(project.dir)}
		for _, namespace := range project.namespaces {
			imports = append(imports, resolve.ImportSpec{Lang: l.spec.LanguageName, Imp: namespace})
		}
		for _, imp := range imports {
			for _, match := range ix.FindRulesByImportWithConfig(c, imp, l.spec.LanguageName) {
				if match.Label.Pkg == project.dir && match.Label != from {
					out = append(out, match.Label.Rel(from.Repo, from.Pkg).String())
				}
			}
		}
	}
	return UnionStrings(nil, out)
}

func (l *SingleLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer KeepDeps(c, from, r)
	if r.Kind() == DenoLibraryKind || r.Kind() == DenoTestKind {
		return
	}
	if l.spec.NpmPackageKind != "" && r.Kind() == l.spec.NpmPackageKind {
		resolveNpmPackage(ix, r, from)
		return
	}
	spec := l.ResolveSpecFor(c, r, from)
	if l.spec.ShadowsStdLib {
		spec.IsStdLib = func(name string) bool {
			own := resolve.ImportSpec{Lang: l.spec.LanguageName, Imp: name}
			return l.spec.IsStdLib(name) && len(ix.FindRulesByImportWithConfig(c, own, l.spec.LanguageName)) == 0
		}
	}
	if l.spec.Provided != nil {
		platform := spec.IsStdLib
		spec.Provided = func(name string) bool { return l.spec.Provided(c, r, name) }
		spec.IsStdLib = func(name string) bool { return platform(name) || spec.Provided(name) }
	}
	if l.spec.WellKnown != nil {
		names, _ := UnwrapImportSet(raw)
		spec.WellKnown = l.spec.WellKnown(c, names)
	}
	if set, ok := raw.(ImportSet); ok && r.Kind() == spec.WantKind {
		names := set.Names
		spec.Optional = func(name string) bool { return set.Optional || set.Conditional[name] }
		spec.Origins, spec.Unqualified, spec.Qualified = set.Origins, set.Unqualified, set.Qualified
		spec.Implicit = slices.Concat(spec.Implicit, set.Projects, set.Runtime)
		spec.ProjectDirs = set.Nearby
		spec.Implicit = append(spec.Implicit, l.linkedLibraries(c, ix, set.Linked, from)...)
		if set.Web || writtenWeb(r) {
			platform := spec.IsStdLib
			spec.IsStdLib = func(name string) bool { return platform(name) || isAspNetCorePlatform(name) }
		}
		spec.Referenced = nil
		for _, name := range set.Packages {
			if !spec.IsStdLib(name) {
				spec.Referenced = append(spec.Referenced, strings.ToLower(name))
			}
		}
		if extra := l.apiImports(c, r, from.Pkg, names); len(extra) > 0 {
			spec.Derived = make(map[string]bool, len(extra))
			for _, name := range extra {
				spec.Derived[name] = true
			}
			raw = WrapImportSet(append(slices.Clone(names), extra...))
		}
	}
	spec.TypesConfigs = l.typesConfigs(c, r, from.Pkg)
	if set, ok := raw.(ImportSet); ok && l.spec.Companions != nil {
		if extra := l.spec.Companions(c, set.Names); len(extra) > 0 {
			spec.Derived = maps.Clone(spec.Derived)
			if spec.Derived == nil {
				spec.Derived = make(map[string]bool, len(extra))
			}
			for _, name := range extra {
				spec.Derived[name] = true
			}
			set.Names = append(slices.Clone(set.Names), extra...)
			raw = set
		}
	}
	ResolveSingle(c, ix, r, raw, from, spec)
	if finish := As[func(*config.Config)](r.PrivateAttr(whenResolvedKey)); finish != nil {
		finish(c)
	}
}

func (l *SingleLang) typesConfigs(c *config.Config, r *rule.Rule, pkg string) []string {
	if r.Kind() != l.spec.LibraryKind {
		return nil
	}
	if slices.Contains(componentLibraries, r.Kind()) {
		return componentTSConfigs(c, r, pkg, depsAttr(l.spec.Kinds[r.Kind()]))
	}
	if r.Kind() != "javascript_library" {
		return nil
	}
	project, ok, err := NearestTypesProject(c, pkg)
	if err != nil {
		l.fail(InPackage(pkg), "%s: %s: %v", l.spec.LanguageName, pkg, err)
		return nil
	}
	if !ok || pkg != project.Dir && !project.Covers(pkg) {
		return nil
	}
	return []string{project.ConfigLabel(c, pkg)}
}

var componentLibraries = []string{"astro_library", "mdx_library", "svelte_library", "vue_library"}

func componentTSConfigs(c *config.Config, r *rule.Rule, pkg, attr string) []string {
	from := label.New(c.RepoName, pkg, r.Name())
	graph := buildGraphOf(c)
	var written []string
	for _, dep := range dependedLabels(r, attr, from) {
		if graph.isWrittenTSConfig(dep) {
			written = append(written, dep.Rel(c.RepoName, pkg).String())
		}
	}
	if len(written) > 0 {
		return written
	}
	switch nearest := NearestTSConfig(c, pkg); {
	case nearest == "":
		return nil
	case nearest == RootTSConfig && pkg == "":
		return []string{":tsconfig"}
	default:
		return []string{nearest}
	}
}

const (
	whenResolvedKey   = "dx_when_resolved"
	noticeUnplacedKey = "dx_notice_unplaced"
)

func NoticeUnplacedOf(r *rule.Rule) { r.SetPrivateAttr(noticeUnplacedKey, true) }

func WhenResolved(r *rule.Rule, finish func(*config.Config)) {
	earlier := As[func(*config.Config)](r.PrivateAttr(whenResolvedKey))
	if earlier == nil {
		r.SetPrivateAttr(whenResolvedKey, finish)
		return
	}
	r.SetPrivateAttr(whenResolvedKey, func(c *config.Config) {
		earlier(c)
		finish(c)
	})
}

func depsAttr(info rule.KindInfo) string {
	if len(info.ResolveAttrs) == 1 {
		for attr := range info.ResolveAttrs {
			return attr
		}
	}
	return "deps"
}

func (l *SingleLang) missingExternal(c *config.Config, pkg, name string) string {
	var hints []string
	if l.spec.MissingExternalHint != nil {
		if hint := l.spec.MissingExternalHint(c, pkg, name); hint != "" {
			hints = append(hints, hint)
		}
	}
	if hint := noLockHint(c, l.spec.External, name); hint != "" {
		hints = append(hints, hint)
	}
	return strings.Join(hints, "; ")
}

func (l *SingleLang) ResolveSpecFor(c *config.Config, r *rule.Rule, from label.Label) ResolveSpec {
	want := l.spec.LibraryKind
	if slices.Contains(l.spec.ExtraKinds, r.Kind()) {
		want = r.Kind()
	}
	var external func(name string) ([]label.Label, string)
	if eco := l.spec.External; eco != "" {
		external = func(name string) ([]label.Label, string) {
			found, hint := writtenExternal(c, eco, name, l.spec.LowerObjects, dependedLabels(r, depsAttr(l.spec.Kinds[want]), from), As[[]label.Label](r.PrivateAttr(packageKey)))
			if len(found) > 1 && slices.Contains(l.spec.AnyHubKinds, r.Kind()) {
				found = found[:1]
			}
			return found, hint
		}
	}
	var conjoined func(name string) bool
	var missing func(pkg, name string) string
	var providers func(name string) []label.Label
	if l.spec.External != "" {
		conjoined = func(name string) bool { return conjoinedExternal(c, l.spec.External, name) }
		providers = func(name string) []label.Label { return externalProviders(c, l.spec.External, name) }
		missing = func(pkg, name string) string { return l.missingExternal(c, pkg, name) }
	}
	report := func(err GenerationError) { l.errors = append(l.errors, err) }
	var reachable func(label.Label) bool
	adopted, isAdopted := adoptionOf(r)
	if isAdopted || r.PrivateAttr(noticeUnplacedKey) != nil {
		report = func(err GenerationError) { unplacedImports.Add(err) }
	}
	if isAdopted {
		reachable = l.reachable(adopted, from.Pkg)
	}
	return ResolveSpec{
		Reachable:         reachable,
		LanguageName:      l.spec.LanguageName,
		WantKind:          want,
		Attr:              depsAttr(l.spec.Kinds[want]),
		CompileDeps:       l.spec.CompileDeps,
		Associates:        l.spec.Associates,
		DefaultImport:     l.spec.DefaultImport,
		SourceSets:        l.spec.SourceSets,
		Unwrap:            UnwrapImportSet,
		UnwrapRefs:        UnwrapRefImportSet,
		Peers:             l.spec.Peers,
		ProvidedBy:        l.spec.ProvidedBy,
		IsStdLib:          l.spec.IsStdLib,
		Candidates:        l.spec.Candidates,
		SharedNames:       l.spec.SharedNames,
		OneProvider:       l.spec.OneProvider,
		LockedPrefixes:    l.spec.LockedPrefixes,
		OwnPackageFirst:   l.spec.OwnPackageFirst,
		PrefersProject:    l.spec.PrefersProject,
		StdLibKind:        l.spec.StdLibKind,
		Lookups:           l.spec.Lookups,
		Groups:            l.spec.Groups,
		UnnamedKinds:      l.spec.UnnamedKinds,
		DerivesNativeDeps: l.spec.DerivesNativeDeps,
		Derives: func(dep label.Label) bool {
			if eco := l.spec.External; eco != "" && slices.Contains(ExternalHubs(c, eco), dep.Repo) {
				return true
			}
			return l.spec.Derives != nil && l.spec.Derives(c, dep)
		},
		ForeignKinds:        l.spec.ForeignKinds,
		Find:                l.spec.Find,
		External:            external,
		Conjoined:           conjoined,
		Providers:           providers,
		MissingExternalHint: missing,
		MarkUsed: func(name string) bool {
			ignore := MatchingIgnore(c, l.spec.LanguageName, name)
			if ignore == nil {
				ignore = MatchingIgnore(c, l.spec.LanguageName, l.spec.RunnerPackages[name])
			}
			if ignore != nil {
				ignore.MarkUsed(from.Pkg)
				return true
			}
			return false
		},
		FailConflict: func(from label.Label, name string) {
			l.fail(InPackage(from.Pkg), "%s: %s: import %q has both an exact resolve mapping and ignore", l.spec.LanguageName, from, name)
		},
		FailUnresolved: func(from label.Label, name, module, hint string) {
			if hint == "" && l.spec.External != "" {
				hint = ExternalElsewhere(c, l.spec.External, name)
			}
			if hint != "" {
				hint += "; "
			}
			if l.spec.LocalHint != nil {
				if local := l.spec.LocalHint(c, from.Pkg, name); local != "" {
					hint = local + "; " + hint
				}
			}
			failure := UnresolvedImportError(c, l.spec.LanguageName, from, name, hint+l.spec.UnresolvedHint)
			if module != "" && module != name {
				failure.Modules = []string{module}
			}
			report(failure)
		},
		FailAmbiguous: func(from label.Label, name string, matches string) {
			report(AmbiguousImportError(c, l.spec.LanguageName, from, name, matches))
		},
	}
}

func HasExt(name string, exts []string) bool {
	for _, ext := range exts {
		if strings.HasSuffix(name, ext) {
			return true
		}
	}
	return false
}

func dropKept(file *rule.File, result language.GenerateResult) language.GenerateResult {
	if file == nil {
		return result
	}
	kept := make(map[string]bool)
	for _, r := range file.Rules {
		if r.ShouldKeep() {
			for _, src := range LocalSources(file, r, "srcs") {
				kept[src] = true
			}
		}
	}
	if len(kept) == 0 {
		return result
	}
	var gen []*rule.Rule
	var imports []any
	for i, r := range result.Gen {
		srcs := r.AttrStrings("srcs")
		covered := len(srcs) > 0
		for _, src := range srcs {
			covered = covered && kept[src]
		}
		if covered {
			continue
		}
		gen = append(gen, r)
		if i < len(result.Imports) {
			imports = append(imports, result.Imports[i])
		}
	}
	result.Gen = gen
	if result.Imports != nil {
		result.Imports = imports
	}
	return result
}
