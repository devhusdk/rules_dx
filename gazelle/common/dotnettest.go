package common

import (
	"fmt"
	"maps"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const runnerAttr = "runner"

var runnerPackages = map[string][]string{
	"nunit":    {"NUnitLite"},
	"xunit":    {"xunit.v3", "xunit.v3.runner.inproc.console"},
	"xunit_v2": {"xunit.runner.utility"},
}

func runnerPackage(c *config.Config, runner string) (string, bool) {
	packages := runnerPackages[runner]
	for _, name := range packages {
		if hasNuGetPackage(c, name) {
			return name, true
		}
	}
	if len(packages) == 0 {
		return "", false
	}
	return packages[0], false
}

func hasRunnerPackage(c *config.Config, runner string) bool {
	_, found := runnerPackage(c, runner)
	return found
}

func readParsed(args language.GenerateArgs, files []string, parse func(content []byte) ParsedSource) []ParsedSource {
	var out []ParsedSource
	for _, file := range files {
		if content, err := ReadText(filepath.Join(args.Dir, filepath.FromSlash(file))); err == nil {
			out = append(out, parse(content))
		}
	}
	return out
}

var qualifiedNameRe = regexp.MustCompile(`[\pL_][\pL\pN_]*(?:\.[\pL_][\pL\pN_]*)+`)

func qualifiedNames(args language.GenerateArgs, files []string, mask func(content []byte) []byte) []string {
	names := make(map[string]bool)
	for _, file := range files {
		if content, err := ReadText(filepath.Join(args.Dir, filepath.FromSlash(file))); err == nil {
			for _, name := range qualifiedNameRe.FindAll(mask(content), -1) {
				names[string(name)] = true
			}
		}
	}
	return slices.Sorted(maps.Keys(names))
}

func writtenPackages(spec ResolveSpec, written []label.Label, own string) []label.Label {
	return slices.DeleteFunc(written, func(dep label.Label) bool {
		return dep.Repo == "" || dep.Repo == own || !slices.ContainsFunc(spec.Qualified, func(name string) bool {
			if lower := strings.ToLower(name); lower == dep.Pkg || dep.Pkg != "" && strings.HasPrefix(lower, dep.Pkg+".") {
				return true
			}
			provider, _ := spec.External(name)
			return len(provider) == 1 && provider[0] == dep
		})
	})
}

func qualifiedProviders(c *config.Config, ix *resolve.RuleIndex, spec ResolveSpec, imports []ImportRef) []label.Label {
	imported := make(map[string]bool, len(imports))
	for _, ref := range imports {
		imported[ref.Root] = true
	}
	var out []label.Label
	for _, name := range spec.Qualified {
		if first, _ := utf8.DecodeRuneInString(name); imported[name] || !unicode.IsUpper(first) || spec.External == nil {
			continue
		}
		for end := strings.LastIndexByte(name, '.'); end > 0; end = strings.LastIndexByte(name[:end], '.') {
			namespace := name[:end]
			local := resolve.ImportSpec{Lang: spec.LanguageName, Imp: namespace}
			if spec.IsStdLib != nil && spec.IsStdLib(namespace) || len(ix.FindRulesByImportWithConfig(c, local, spec.LanguageName)) > 0 {
				break
			}
			if provider, _ := spec.External(namespace); len(provider) > 0 {
				if len(provider) == 1 && !spec.platformHas(namespace, provider) {
					out = append(out, provider[0])
				}
				break
			}
		}
	}
	return out
}

func (spec ResolveSpec) platformHas(namespace string, provider []label.Label) bool {
	for end := strings.LastIndexByte(namespace, '.'); end > 0 && spec.IsStdLib != nil; end = strings.LastIndexByte(namespace[:end], '.') {
		if parent := namespace[:end]; spec.IsStdLib(parent) {
			inherited, _ := spec.External(parent)
			return slices.Equal(inherited, provider)
		}
	}
	return false
}

func (t *TestSpec) projectSources(args language.GenerateArgs, kinds map[string]rule.KindInfo, project string) []string {
	generated := generatedTestNames(args.File, t)
	owned := FileOwners(args, kinds).Where(func(o Owner) bool {
		return o.Ours() && o.Attr == "srcs" && isTestKind(t, o.Kind) && o.Name != project && !generated[o.Name]
	})
	return slices.DeleteFunc(slices.Clone(args.RegularFiles), func(file string) bool { return owned[file] })
}

func (s ClassLangSpec) projectName(args language.GenerateArgs) (string, error) {
	return dirLibraryName(args, SingleDirSpec{DirName: DirTargetName, NameSuffix: s.nameSuffix(args)})
}

func (s ClassLangSpec) projectParsed(args language.GenerateArgs, kinds map[string]rule.KindInfo, tests *TestSpec, parse func(content []byte) ParsedSource) ([]string, []ParsedSource) {
	name, err := s.projectName(args)
	if err != nil {
		return nil, nil
	}
	files := tests.projectSources(args, kinds, name)
	return files, readParsed(args, slices.DeleteFunc(slices.Clone(files), func(name string) bool { return !HasExt(name, s.Exts) }), parse)
}

func (s ClassLangSpec) testProjects(args language.GenerateArgs, kinds map[string]rule.KindInfo, tests *TestSpec, references []projectReference) []string {
	var out []string
	for _, reference := range references {
		found := Cached(args.Config, "test_project"+s.LanguageName, reference.dir, func() string {
			target, ok := s.Projects.argsOf(args.Config, reference.dir)
			if !ok {
				return ""
			}
			_, all := s.projectParsed(target, kinds, tests, s.Parse)
			name, err := s.projectName(target)
			if err != nil || !slices.ContainsFunc(all, ParsedSource.hasTests) {
				return ""
			}
			return "//" + reference.dir + ":" + name
		})
		if found != "" && reference.dir != args.Rel {
			out = append(out, found)
		}
	}
	return out
}

type linkedProject struct {
	dir        string
	namespaces []string
}

func (s ClassLangSpec) linkedProjects(args language.GenerateArgs, references []projectReference) []linkedProject {
	var out []linkedProject
	for _, reference := range references {
		if !reference.linked || reference.dir == args.Rel {
			continue
		}
		namespaces := Cached(args.Config, "linked_project"+s.LanguageName, reference.dir, func() []string {
			target, ok := s.Projects.argsOf(args.Config, reference.dir)
			if !ok {
				return nil
			}
			var names []string
			sources := slices.DeleteFunc(slices.Clone(target.RegularFiles), func(name string) bool { return !HasExt(name, s.Exts) })
			for _, source := range readParsed(target, sources, s.Parse) {
				names = UnionStrings(names, source.Packages)
			}
			return names
		})
		out = append(out, linkedProject{dir: reference.dir, namespaces: namespaces})
	}
	return out
}

func (p ParsedSource) hasTests() bool { return p.Tests }

var testAttributes = map[string]bool{
	"Test": true, "TestCase": true, "TestCaseSource": true, "TestMethod": true, "DataTestMethod": true,
}

func IsTestAttribute(name string) bool {
	name = strings.TrimSuffix(name[strings.LastIndex(name, ".")+1:], "Attribute")
	return testAttributes[name] || strings.HasSuffix(name, "Fact") || strings.HasSuffix(name, "Theory")
}

func (s SingleDirSpec) asProjectProgram(kind string) SingleDirSpec {
	s.AltKinds = []string{s.LibraryKind}
	s.LibraryKind = kind
	s.Binaries, s.Friends = nil, false
	return s
}

func (s SingleDirSpec) asProjectTest(tests *TestSpec, isSource func(name string) bool) SingleDirSpec {
	s.AltKinds = []string{s.LibraryKind}
	s.LibraryKind, s.IsSource = tests.Kind, isSource
	s.Tests, s.Binaries, s.Friends = nil, nil, false
	s.Stale = tests.generatedTest
	return s
}

func keepLibrarySettings(args language.GenerateArgs, test *rule.Rule, libraryKind string) {
	if args.File == nil {
		return
	}
	for _, old := range args.File.Rules {
		if old.Kind() != libraryKind || old.Name() != test.Name() {
			continue
		}
		carrySettings(old, test, old.AttrKeys())
	}
}

func carrySettings(from, to *rule.Rule, attrs []string) {
	for _, attr := range attrs {
		if !slices.Contains([]string{"name", "srcs", "deps", "internals_visible_to", "visibility"}, attr) {
			to.SetAttr(attr, from.Attr(attr))
		}
	}
}

var testOnlyAttrs = []string{"args", "env", "env_inherit", "flaky", "local", "runner", "shard_count", "size", "timeout"}

type replacedTest struct {
	old      *rule.Rule
	settings []string
}

func lostProjectTest(args language.GenerateArgs, kinds map[string]rule.KindInfo, kind, name string) *replacedTest {
	old := ExistingRule(args.File, kind, name)
	if old == nil || old.ShouldKeep() || HasComputedSources(old) || NewEntries(args, kinds).BuiltByMacro(old) {
		return nil
	}
	if !slices.ContainsFunc(LocalSources(args.File, old, "srcs"), func(src string) bool { return !sourceOnDisk(args.Dir, src) }) {
		return nil
	}
	settings := NewEntries(args, kinds).EditedAttrs(old)
	if slices.ContainsFunc(settings, func(attr string) bool { return slices.Contains(testOnlyAttrs, attr) }) {
		return nil
	}
	return &replacedTest{old: old, settings: settings}
}

func (t *replacedTest) into(result *language.GenerateResult, libraryKind string) {
	if t == nil {
		return
	}
	for _, r := range result.Gen {
		if r.Kind() == libraryKind && r.Name() == t.old.Name() {
			carrySettings(t.old, r, t.settings)
			result.Empty = append(result.Empty, rule.NewRule(t.old.Kind(), t.old.Name()))
		}
	}
}

func (s ImportSet) WithOptional(names ...string) ImportSet {
	optional := make(map[string]bool, len(s.Conditional)+len(names))
	maps.Copy(optional, s.Conditional)
	for _, name := range names {
		optional[name] = true
	}
	s.Names, s.Conditional = UnionStrings(s.Names, names), optional
	return s
}

func enclosingNamespaces(sources []ParsedSource) []string {
	var out []string
	for _, src := range sources {
		for _, name := range src.Packages {
			for name != "" {
				out = append(out, name)
				name = name[:max(strings.LastIndexByte(name, '.'), 0)]
			}
		}
	}
	return out
}

func packagedPlatformImports(c *config.Config, sources []ParsedSource, isStdLib func(string) bool) []string {
	var out []string
	for _, src := range sources {
		for _, name := range src.Imports {
			if isStdLib(name) && len(externalProviders(c, "nuget", name)) > 0 {
				out = UnionStrings(out, []string{name})
			}
		}
	}
	return out
}

func ownNames(args language.GenerateArgs, files []string, parse func(content []byte) ParsedSource, class func(file string) string) map[string]bool {
	own := make(map[string]bool)
	for _, file := range files {
		sources := readParsed(args, []string{file}, parse)
		for _, name := range enclosingNamespaces(sources) {
			own[name] = true
		}
		for _, src := range sources {
			for _, name := range src.Packages {
				own[name+"."+class(file)] = true
			}
		}
	}
	return own
}

func (s ImportSet) ownRelative(own map[string]bool) []string {
	return slices.DeleteFunc(slices.Clone(s.Names), func(name string) bool {
		return !slices.ContainsFunc(s.Origins[name], func(origin ImportOrigin) bool {
			return slices.ContainsFunc(origin.Packages, func(pkg string) bool { return own[pkg+"."+name] })
		})
	})
}

func lockedPackage(c *config.Config, ecosystem, name string) []string {
	labels, _ := ExternalLabels(c, ecosystem, name)
	var out []string
	for _, l := range labels {
		if strings.EqualFold(l.Pkg, name) {
			out = append(out, l.String())
		}
	}
	return out
}

func hasNuGetPackage(c *config.Config, name string) bool {
	return len(lockedPackage(c, "nuget", name)) > 0
}

func (p ParsedSource) uses(namespace string) bool {
	return slices.ContainsFunc(p.Imports, func(name string) bool {
		return name == namespace || strings.HasPrefix(name, namespace+".")
	})
}

func (p ParsedSource) mayTest() bool {
	return p.Main || p.usesTests()
}

func (p ParsedSource) usesTests() bool {
	return p.Tests || slices.ContainsFunc([]string{"NUnit", "Xunit", "Microsoft.VisualStudio.TestTools"}, p.uses)
}

func projectReplacing(ix func(name string) []resolve.FindResult, pkg label.Label, name string) []resolve.FindResult {
	for ; name != ""; name = name[:max(strings.LastIndexByte(name, '.'), 0)] {
		if strings.EqualFold(name, pkg.Pkg) {
			return slices.DeleteFunc(slices.Clone(ix(name)), func(m resolve.FindResult) bool {
				return !strings.EqualFold(path.Base(m.Label.Pkg), pkg.Pkg)
			})
		}
	}
	return nil
}

func dotnetRunner(c *config.Config, sources []ParsedSource) string {
	uses := func(framework string) bool {
		return slices.ContainsFunc(sources, func(src ParsedSource) bool { return src.uses(framework) })
	}
	nunit := uses("NUnit") && hasRunnerPackage(c, "nunit")
	xunit := ""
	if uses("Xunit") {
		for _, runner := range []string{"xunit", "xunit_v2"} {
			if xunit == "" && hasRunnerPackage(c, runner) {
				xunit = runner
			}
		}
	}
	if !nunit {
		return xunit
	}
	if xunit != "" {
		return ""
	}
	return "nunit"
}

func noticeMissingXunitRunner(args language.GenerateArgs, r *rule.Rule, sources []ParsedSource) {
	runner := r.AttrString(runnerAttr)
	if runner != "" && runner != "nunit" || hasRunnerPackage(args.Config, "xunit") || hasRunnerPackage(args.Config, "xunit_v2") {
		return
	}
	xunit2 := slices.ContainsFunc([]string{"xunit", "xunit.core", "xunit.assert"}, func(name string) bool { return hasNuGetPackage(args.Config, name) })
	if !xunit2 || !slices.ContainsFunc(sources, func(src ParsedSource) bool { return src.uses("Xunit") }) {
		return
	}
	pkg, _ := runnerPackage(args.Config, "xunit_v2")
	NoticeSkippedFile(BuildFilePath(args.Config, args.Rel), fmt.Sprintf("%s %q cannot run its xUnit tests without the %s package: run `dx add --apply nuget:%s`", r.Kind(), r.Name(), pkg, pkg))
}

func setDotnetRunner(args language.GenerateArgs, r *rule.Rule, imports ImportSet, sources []ParsedSource) ImportSet {
	if slices.ContainsFunc(sources, func(src ParsedSource) bool { return src.Main }) {
		return imports
	}
	if runner := dotnetRunner(args.Config, sources); runner != "" {
		r.SetAttr(runnerAttr, runner)
	} else if args.File != nil {
		for _, old := range args.File.Rules {
			if old.Kind() == r.Kind() && old.Name() == r.Name() && old.Attr(runnerAttr) != nil {
				r.SetAttr(runnerAttr, old.Attr(runnerAttr))
			}
		}
	}
	noticeMissingXunitRunner(args, r, sources)
	if pkg, _ := runnerPackage(args.Config, r.AttrString(runnerAttr)); pkg != "" {
		imports.Names = UnionStrings(imports.Names, []string{pkg})
	}
	return imports
}
