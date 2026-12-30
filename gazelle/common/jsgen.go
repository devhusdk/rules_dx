package common

import (
	"cmp"
	"errors"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

type JSSource struct {
	Name      string
	Src       string
	Test      bool
	Imports   []string
	Entry     bool
	Exports   bool
	Refs      []ImportRef
	Library   string
	Libraries []string
	Held      bool
	Tie       error
	Joined    bool
	Cycle     []string
	CycleRefs []ImportRef
}

type JSNaming struct {
	Language    string
	LibraryKind string
	TestKind    string
	Typed       bool
	Exts        []string
	ModuleName  func(src string) string
	IsTest      func(src string) bool
	IsEntry     func(src string) bool
	CanRun      func(src string) bool
}

func (n JSNaming) Kind(source JSSource) string {
	if source.Test {
		return n.TestKind
	}
	return n.LibraryKind
}

// Why: a library or test of the wrong kind for its file is replaced by a target with the same name, but plain jest can't run the test of a web framework.
func (n JSNaming) WithoutOtherTargets(owners *Owners, sources []JSSource) []JSSource {
	return slices.DeleteFunc(sources, func(source JSSource) bool {
		return slices.ContainsFunc(owners.Of(source.Src), func(o Owner) bool {
			return o.Ours() && (o.Name == source.Name && o.Kind != n.LibraryKind && o.Kind != n.TestKind || source.Test && isWebFrameworkKind(o.Kind, "_test"))
		})
	})
}

func (n JSNaming) FindHolders(args language.GenerateArgs, owners *Owners, sources []JSSource) {
	for i := range sources {
		source := &sources[i]
		kind := n.Kind(*source)
		name, err := owners.Choose([]string{source.Src}, kind, source.Name)
		source.Library, source.Tie = cmp.Or(name, source.Name), err
		if holders, _ := owners.Names(source.Src, kind); len(holders) > 0 {
			source.Libraries = holders
		} else {
			source.Libraries = []string{source.Name}
		}
		existing := ExistingRule(args.File, kind, name)
		source.Held = err != nil || name != "" && (name != source.Name || existing == nil || !n.Generates(args, existing))
	}
}

func (n JSNaming) Generates(args language.GenerateArgs, r *rule.Rule) bool {
	for _, attr := range []string{"srcs", "declaration_srcs"} {
		expr := r.Attr(attr)
		if expr == nil {
			continue
		}
		if _, literal := expr.(*build.ListExpr); !literal {
			return false
		}
		files := slices.DeleteFunc(LocalSources(args.File, r, attr), func(src string) bool { return !sourceOnDisk(args.Dir, src) })
		if len(files) == 0 {
			continue
		}
		return len(files) == 1 && HasExt(files[0], n.Exts) && NamedByDx(args, files[0], r.Name())
	}
	return true
}

func (n JSNaming) isTest(args language.GenerateArgs, src string, content []byte) (bool, error) {
	if n.IsTest(src) {
		return true, nil
	}
	inTests := slices.Contains(strings.Split(path.Dir(path.Join(args.Rel, src)), "/"), jestTestsDir)
	if !inTests || HasExt(src, declarationSuffixes) || !callsJestTests(content) {
		return false, nil
	}
	return runsJest(args.Config, args.Rel)
}

func failTestName(rep Reporter, c *config.Config, rel, language, file string) {
	rep.Fail(InPackage(rel), "%s: %s holds tests, and test files are *.test%s: %s", language, file, path.Ext(file), scriptTestMove(c, file))
}

func ReadJSSources(args language.GenerateArgs, naming JSNaming, srcs []string, rep Reporter) []JSSource {
	var sources []JSSource
	names := NewWebNames(args)
	for _, src := range srcs {
		content, err := ReadSource(filepath.Join(args.Dir, src))
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: read %s: %v", naming.Language, args.Rel, src, err)
			continue
		}
		name, err := names.Of(src)
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: %v", naming.Language, args.Rel, err)
			continue
		}
		test, err := naming.isTest(args, src, content)
		if err != nil {
			FailManifest(rep, err)
			return nil
		}
		accepted := false
		if test && naming.Typed && !namedTestScript(src) {
			setup, setupErr := NearestSpecSetup(args.Config, args.Rel)
			if setupErr == nil {
				accepted, setupErr = setup.acceptsSpec(args.Config, path.Join(args.Rel, src))
			}
			if setupErr != nil {
				rep.Fail(InPackage(args.Rel), "%s: %s: %v", naming.Language, args.Rel, setupErr)
				return nil
			}
		}
		if test && !accepted && !namedTestScript(src) {
			file := path.Join(args.Rel, src)
			failTestName(rep, args.Config, args.Rel, naming.Language, file)
			for _, compiled := range slices.Compact(compiledNames(file)) {
				if IsFile(args.Config, compiled) {
					failTestName(rep, args.Config, args.Rel, naming.Language, compiled)
				}
			}
		}
		entry, err := naming.isProgram(args, src, content)
		if err != nil {
			FailManifest(rep, err)
			return nil
		}
		dir := path.Join(args.Rel, path.Dir(src))
		refs := ParseSourceImportRefs(args.Config, src, content, dir)
		runtime, err := jsxRuntime(args.Config, dir, src, content)
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: %v", naming.Language, args.Rel, err)
			continue
		}
		helpers, err := importedHelpers(args.Config, dir, src)
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: %v", naming.Language, args.Rel, err)
			continue
		}
		replaced, err := browserReplacements(args.Config, dir, src)
		if err != nil {
			FailManifest(rep, err)
			return nil
		}
		var manifest []ImportRef
		if naming.Typed && !HasExt(src, declarationSuffixes) {
			if manifest, err = moduleManifest(args.Config, dir); err != nil {
				FailManifest(rep, err)
				return nil
			}
		}
		refs = withoutGeneratedModules(args.Config, args.Rel, slices.Concat(refs, runtime, helpers, manifest, replaced))
		sources = append(sources, JSSource{
			Name:    name,
			Src:     src,
			Test:    test,
			Imports: packagesOf(refs),
			Entry:   entry && !test,
			Exports: entry && ExportsNames(content),
			Refs:    naming.resolvable(args.Config, refs),
		})
	}
	return sources
}

const helpersPackage = "tslib"

func importedHelpers(c *config.Config, dir, src string) ([]ImportRef, error) {
	if len(compiledNames(src)) == 0 {
		return nil, nil
	}
	modes, err := NearestTSModes(c, dir)
	if err != nil || !modes.ImportsHelpers {
		return nil, err
	}
	return []ImportRef{{Spec: helpersPackage, Root: helpersPackage, Optional: true}}, nil
}

func jsxRuntime(c *config.Config, dir, src string, content []byte) ([]ImportRef, error) {
	if !HasExt(src, []string{".tsx"}) {
		return nil, nil
	}
	used, pragma := scanJSX(content)
	if !used {
		return nil, nil
	}
	modes, err := NearestTSModes(c, dir)
	if err != nil || !modes.ImportsJSXRuntime && pragma == "" {
		return nil, err
	}
	spec := cmp.Or(pragma, modes.JSXImportSource) + "/jsx-runtime"
	return parseRefs(nil, dir, func(_ []byte, add func(ImportRef)) { add(ImportRef{Spec: spec}) }), nil
}

func moduleManifest(c *config.Config, dir string) ([]ImportRef, error) {
	manifestDir, module, err := ModuleManifestDir(c, dir)
	if err != nil || !module {
		return nil, err
	}
	configDir, ok := NearestDir(c, dir, tsConfigName)
	if !ok {
		return nil, nil
	}
	covered, module, err := ModuleManifestDir(c, configDir)
	if err != nil || module && covered == manifestDir {
		return nil, err
	}
	up, err := filepath.Rel(filepath.FromSlash(dir), filepath.Join(filepath.FromSlash(manifestDir), npmManifestFile))
	if err != nil {
		return nil, err
	}
	return parseRefs(nil, dir, func(_ []byte, add func(ImportRef)) { add(ImportRef{Spec: "./" + filepath.ToSlash(up), Optional: true}) }), nil
}

const (
	nodeRunner     = "node"
	nodeTestModule = "node:test"
	editorModule   = "vscode"
)

var runnerImports = []struct{ module, runner string }{
	{nodeTestModule, nodeRunner},
	{vitestRunner, vitestRunner},
	{"@jest/globals", jestRunner},
}

var typedForNode = []string{vitestRunner, "vite"}

const (
	playwrightModule   = "@playwright/test"
	typescriptTestKind = "typescript_test"
)

var foreignRunners = []string{playwrightModule, "ava", "bun:test", "mocha", "tap", "tape", "uvu"}

var jestOnlyAttrs = []string{"config", "snapshots", "run_in_band", "colors", "auto_configure_reporters", "auto_configure_test_sequencer", "snapshots_ext", "quiet_snapshot_updates", "node_modules"}

func ranFile(src string) string {
	if compiled := compiledNames(src); len(compiled) > 0 {
		return compiled[len(compiled)-1]
	}
	return src
}

func packagesOf(refs []ImportRef) []string {
	var out []string
	for _, ref := range refs {
		if !ref.Relative {
			out = append(out, NpmPackageName(ref.Root))
		}
	}
	return out
}

func needsNodeTypes(refs []ImportRef) bool {
	return slices.ContainsFunc(refs, func(ref ImportRef) bool {
		return ref.Root == nodeTestModule || !ref.Relative && slices.Contains(typedForNode, NpmPackageName(ref.Root))
	})
}

func (n JSNaming) resolvable(c *config.Config, refs []ImportRef) []ImportRef {
	refs = withEditorModule(c, refs)
	if n.Typed {
		refs = withDeclaredTypes(c, refs)
	}
	return JSImportRefs(refs)
}

func npmHas(c *config.Config, name string) bool {
	labels, _ := ExternalLabels(c, "npm", name)
	return len(labels) > 0
}

func withEditorModule(c *config.Config, refs []ImportRef) []ImportRef {
	out := slices.Clone(refs)
	for i, ref := range refs {
		if !ref.Relative && ref.Root == editorModule {
			out[i].Optional = ref.Optional || npmHas(c, typesPackage(editorModule)) && !npmHas(c, editorModule)
		}
	}
	return out
}

func withDeclaredTypes(c *config.Config, refs []ImportRef) []ImportRef {
	out := slices.Clone(refs)
	var types []string
	if needsNodeTypes(refs) {
		types = append(types, nodeTypes)
	}
	for i, ref := range refs {
		if ref.Relative {
			continue
		}
		if name := typesPackage(ref.Root); npmHas(c, name) {
			types = append(types, name)
			out[i].Optional = ref.Optional || ref.TypeOnly && !npmHas(c, ref.Root)
		}
	}
	slices.Sort(types)
	for _, name := range slices.Compact(types) {
		if !slices.ContainsFunc(out, func(ref ImportRef) bool { return !ref.Relative && ref.Root == name }) {
			out = append(out, ImportRef{Spec: name, Root: name, Optional: true})
		}
	}
	return out
}

func (n JSNaming) isNodeTest(args language.GenerateArgs, r *rule.Rule) bool {
	srcs := ExprSources(args.File, r.Attr("srcs"))
	if r.AttrString("runner") != nodeRunner || KeptAttr(r, "runner") || HasComputedSources(r) || len(srcs) != 1 {
		return false
	}
	return NamedByDx(args, srcs[0], r.Name()) && r.AttrString("main") == ranFile(srcs[0])
}

func (n JSNaming) LostLibrary(args language.GenerateArgs, r *rule.Rule) bool {
	onlyDeps := r.Attr("deps") != nil && r.Attr("qml_srcs") == nil && len(ruleSources(args.File, r)) == 0
	return !onlyDeps && n.Generates(args, r)
}

func (n JSNaming) LostTest(args language.GenerateArgs, r *rule.Rule) bool {
	return n.Generates(args, r) && (r.AttrString("runner") == "" || (IsVitest(r) && !KeptAttr(r, "runner") || n.isNodeTest(args, r)) && !HasSourceOnDisk(args, r))
}

type JSTests struct {
	args         language.GenerateArgs
	naming       JSNaming
	customRunner map[string]bool
	left         map[string]bool
}

func NewJSTests(args language.GenerateArgs, naming JSNaming) *JSTests {
	return &JSTests{
		args:         args,
		naming:       naming,
		customRunner: CustomRunnerTests(args.File, args.OtherGen, naming.TestKind, jestRunner, vitestRunner),
		left:         make(map[string]bool),
	}
}

func (t *JSTests) HasCustomRunner(source JSSource) bool { return t.customRunner[source.Name] }

func (t *JSTests) Left() map[string]bool { return t.left }

func (t *JSTests) Rule(source JSSource) (r *rule.Rule, refs []ImportRef, err error) {
	existing := ExistingRule(t.args.File, t.naming.TestKind, source.Name)
	runner, reason, err := t.runner(source, existing)
	if err != nil {
		return nil, nil, err
	}
	var settings map[string]string
	if reason == "" && runner == vitestRunner {
		var found bool
		if settings, found, err = vitestSettings(t.args); err != nil {
			return nil, nil, err
		}
		if !found {
			reason = "add \"" + vitestRunner + "\" to devDependencies in " + npmManifestFile
		}
	}
	if reason == "" && runner != jestRunner && existing != nil && existing.AttrString("runner") == "" && !t.leaveJest(existing) {
		runner = jestRunner
	}
	r = rule.NewRule(t.naming.TestKind, source.Name)
	r.SetAttr("srcs", []string{source.Src})
	refs = source.Refs
	var setup *JestSetup
	switch {
	case reason != "":
	case runner == nodeRunner:
		r.SetAttr("main", ranFile(source.Src))
		r.SetAttr("runner", nodeRunner)
	case runner == vitestRunner:
		applyVitest(t.args, r, existing, settings)
		refs = vitestRefs(source.Refs)
	default:
		setup, err = NewJestSetup(t.args)
		if manifest := (*ManifestError)(nil); errors.As(err, &manifest) {
			return nil, nil, err
		}
		if err != nil {
			reason = err.Error() + " to run it with jest, or \"" + vitestRunner + "\" to run it with vitest"
			break
		}
		setup.Apply(r)
	}
	if reason != "" {
		t.left[source.Name] = true
		if file := path.Join(t.args.Rel, source.Src); !namedByRule(t.args, file, t.naming.TestKind) {
			NoticeSkippedFile(file, "gets no generated test: "+reason)
		}
		return nil, nil, nil
	}
	return r, refs, nil
}

func (t *JSTests) runner(source JSSource, existing *rule.Rule) (runner, reason string, err error) {
	if existing != nil && existing.AttrString("runner") != "" {
		return existing.AttrString("runner"), "", nil
	}
	for _, known := range runnerImports {
		if slices.Contains(source.Imports, known.module) {
			runner = known.runner
			break
		}
	}
	if runner == "" {
		if t.naming.TestKind == typescriptTestKind && slices.Contains(source.Imports, playwrightModule) {
			return "", "it imports \"" + playwrightModule + "\": list it in the srcs of a typescript_playwright_test, which you write yourself", nil
		}
		if i := slices.IndexFunc(source.Imports, func(name string) bool { return slices.Contains(foreignRunners, name) }); i >= 0 {
			return "", "it imports \"" + source.Imports[i] + "\", and dx writes tests for jest, vitest and node:test; use one of those, or add \"# gazelle:exclude " + source.Src + "\"", nil
		}
		if runner, err = usualRunner(t.args.Config, t.args.Rel); err != nil {
			return "", "", err
		}
	}
	return runner, "", nil
}

func (t *JSTests) leaveJest(existing *rule.Rule) bool {
	edited := NewEntries(t.args, nil).EditedAttrs(existing)
	if existing.Attr("runner") != nil || slices.ContainsFunc(edited, func(attr string) bool { return slices.Contains(jestOnlyAttrs, attr) }) {
		return false
	}
	for _, attr := range append([]string{"node_options"}, jestOnlyAttrs...) {
		if !slices.Contains(edited, attr) {
			existing.DelAttr(attr)
		}
	}
	return true
}

func vitestRefs(refs []ImportRef) []ImportRef {
	return WithOptionalRefs(refs, vitestPackages)
}

func WithOptionalRefs(refs []ImportRef, packages []string) []ImportRef {
	out := slices.Clone(refs)
	for _, name := range packages {
		if !slices.ContainsFunc(out, func(ref ImportRef) bool { return !ref.Relative && NpmPackageName(ref.Root) == name }) {
			out = append(out, ImportRef{Spec: name, Root: name, Optional: true})
		}
	}
	SortRefs(out)
	return out
}

const (
	npmPackageKind       = "npm_package"
	excludedSourcesAttr  = "exclude_srcs_patterns"
	replacedPrefixesAttr = "replace_prefixes"
)

func init() {
	RegisterWrittenAttr(excludedSourcesAttr, []string{npmPackageKind}, onlyValue(compiledExclusions()))
	RegisterWrittenAttr(replacedPrefixesAttr, []string{npmPackageKind}, onlyValue(compiledPrefixes()))
}

func compiledExclusions() []string { return []string{npmManifestFile} }

func compiledPrefixes() map[string]string { return map[string]string{compiledManifestName + "/": ""} }

func CompileNpmManifest(args language.GenerateArgs, result language.GenerateResult) (language.GenerateResult, error) {
	compiled, err := NamesTypeScriptEntry(args.Config, args.Rel)
	if err != nil {
		return result, err
	}
	pkg := result.Gen[len(result.Gen)-1]
	if !compiled {
		if ExistingRule(args.File, NpmManifestKind, compiledManifestName) != nil {
			if existing := ExistingRule(args.File, pkg.Kind(), pkg.Name()); existing != nil {
				existing.DelAttr(excludedSourcesAttr)
				existing.DelAttr(replacedPrefixesAttr)
			}
			result.Empty = append(result.Empty, rule.NewRule(NpmManifestKind, compiledManifestName))
		}
		return result, nil
	}
	srcs := pkg.AttrStrings("srcs")
	srcs[slices.Index(srcs, npmManifestFile)] = ":" + compiledManifestName
	pkg.SetAttr("srcs", srcs)
	pkg.SetAttr(excludedSourcesAttr, compiledExclusions())
	pkg.SetAttr(replacedPrefixesAttr, compiledPrefixes())
	manifest := rule.NewRule(NpmManifestKind, compiledManifestName)
	manifest.SetAttr("src", npmManifestFile)
	result.Gen = append(result.Gen, manifest)
	result.Imports = append(result.Imports, WrapRefImportSet(nil))
	return result, nil
}

func AddNpmPackage(result language.GenerateResult, kind, name string, libraries []string) language.GenerateResult {
	slices.Sort(libraries)
	srcs := []string{npmManifestFile}
	for _, library := range slices.Compact(libraries) {
		srcs = append(srcs, ":"+library)
	}
	pkg := rule.NewRule(kind, name)
	pkg.SetAttr("srcs", srcs)
	pkg.SetAttr("visibility", []string{"//visibility:public"})
	result.Gen = append(result.Gen, pkg)
	result.Imports = append(result.Imports, WrapRefImportSet(nil))
	return result
}
