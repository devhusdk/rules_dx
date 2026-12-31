package common

import (
	"cmp"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type ClassLangSpec struct {
	MixedPackages  bool
	LanguageName   string
	LibraryKind    string
	MainRule       string
	Android        bool
	DefsPackage    string
	UnresolvedHint string
	Exts           []string
	TestNames      TestNames
	ClassIDs       bool
	PackageIDs     bool
	Parse          func(content []byte) ParsedSource
	IsStdLib       func(name string) bool
	Provided       func(c *config.Config, r *rule.Rule, name string) bool
	Candidates     func(name string) []string
	OrderSrcs      func(name string, sources []string, contents map[string][]byte, parsed map[string]ParsedSource) ([]string, error)
	MakeRule       func(name string, sources []string, headers []string) *rule.Rule
	External       string
	LowerObjects   bool
	Tests          *TestSpec
	TestClass      bool
	BenchKind      string
	SbtFrameworks  []SbtFramework
	Binary         bool
	Binaries       *BinarySpec
	Friends        bool
	SharedNames    bool
	Peers          []string
	CompileDeps    []string
	Associates     bool
	DefaultImport  func(name string) string
	SourceSets     SourceSetPicker
	CommonSource   func(c *config.Config, dir, src string) bool
	FileClass      func(stem string) string
	Projects       *ProjectFolders
	Dotnet         bool
	Mask           func(content []byte) []byte
	Runtime        string
	Companions     func(c *config.Config, names []string) []string
	Resources      bool
	MavenLayout    bool
	Processors     bool
	SourcePlugins  func(imports []string) []string
	PluginKind     string
	ParsesAhead    bool
	OptIns         func(c *config.Config, rel string, test bool) []string
}

func (s ClassLangSpec) Spec() SingleLangSpec {
	isSource := func(name string) bool { return HasExt(name, s.Exts) }
	isTest := func(name string) bool { return s.TestNames.match(name, s.Exts) }
	var ahead *parseAhead
	if s.ParsesAhead {
		ahead = &parseAhead{parse: s.Parse, exts: s.Exts}
		s.Parse = ahead.get
	}
	parse := s.Parse
	if s.Projects != nil && s.Projects.circles != nil {
		s.Projects.circles.parse = s.Parse
		parse = s.Projects.circles.take
	}
	helpers := testHelpers{parse: parse, exts: s.Exts, named: s.TestNames, byContent: s.Dotnet, layout: s.MavenLayout, benches: s.BenchKind != "", read: make(map[string]ParsedSource), absorbed: make(map[string]ParsedSource)}
	compiled := s.Exts
	if s.Projects.absorbs() {
		compiled = append(slices.Clone(s.Exts), absorbedExt)
	}
	identity := func(name string) string { return ClassIdentity(path.Base(name), compiled) }
	var parsed map[string]ParsedSource
	if s.PackageIDs {
		parsed = make(map[string]ParsedSource)
	}
	var tests *TestSpec
	if s.Tests != nil {
		t := *s.Tests
		if t.IsSource == nil {
			t.IsSource = func(name string) bool {
				return isSource(name) && (isTest(name) && !helpers.in(name) || helpers.declared[name] || helpers.removed(name))
			}
		}
		if s.TestClass {
			t.Make = func(name, src string, _ []byte, parsed ParsedSource) (*rule.Rule, error) {
				if parsed.PackageErr != nil {
					return nil, parsed.PackageErr
				}
				class := identity(src)
				several := parsed.testsBeside(class)
				if parsed.Package != "" {
					class = parsed.Package + "." + class
				}
				r := rule.NewRule(t.Kind, name)
				r.SetAttr("srcs", []string{src})
				r.SetAttr(testClassAttr, class)
				r.SetPrivateAttr(junitKey, junitUseOf(parsed))
				r.SetPrivateAttr(allClassesKey, several)
				return r, nil
			}
		}
		if s.BenchKind != "" {
			t.addBenchmarks(s.BenchKind)
		}
		tests = &t
	}
	binaries := s.Binaries
	if s.Binary {
		binaries = &BinarySpec{MainClass: true, FileClass: s.FileClass}
	}
	var foreign *foreignSources
	if s.Dotnet && s.Projects != nil {
		foreign = &foreignSources{projectExt: s.Projects.fileExt, exts: s.Exts, language: s.LanguageName}
	}
	spec := SingleLangSpec{
		LanguageName:   s.LanguageName,
		LibraryKind:    s.LibraryKind,
		Kinds:          map[string]rule.KindInfo{s.LibraryKind: LibraryKindInfo()},
		DefsPackage:    s.DefsPackage,
		ImportAttr:     "srcs",
		IsImportSource: isSource,
		CompilesSource: func(name string) bool { return HasExt(name, compiled) },
		IsTestSource:   isTest,
		SharedTests:    true,
		IsStdLib:       s.IsStdLib,
		Provided:       s.Provided,
		Companions:     s.Companions,
		UnresolvedHint: s.UnresolvedHint,
		Candidates:     s.Candidates,
		SharedNames:    s.SharedNames,
		Peers:          s.Peers,
		CompileDeps:    s.CompileDeps,
		Associates:     s.Associates,
		DefaultImport:  s.DefaultImport,
		SourceSets:     s.SourceSets,
		PrefersProject: s.Dotnet,
		External:       s.External,
		LowerObjects:   s.LowerObjects,
		Generate: func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
			if ahead != nil {
				ahead.start(args.Config.RepoRoot)
			}
			if s.Resources && inResources(args.Config, args.Rel) {
				return language.GenerateResult{}
			}
			args.RegularFiles = slices.DeleteFunc(slices.Clone(args.RegularFiles), func(name string) bool {
				return leftOutByCompiler(args.Config, path.Join(args.Rel, name))
			})
			mixed := s.MixedPackages
			if s.Projects != nil {
				joined, together, ok := s.Projects.Join(args, kinds, s.LanguageName, rep)
				if args, mixed = joined, mixed || together; !ok {
					return language.GenerateResult{}
				}
			}
			if foreign != nil {
				if s.Projects.IsRoot(args.Config, args.Rel) {
					args = foreign.join(args)
				} else if !holdsDotnetProject(args.Config, args.Rel) {
					args.RegularFiles = foreign.compiledElsewhere(args.Config, rep.Fail, args.Rel, args.RegularFiles)
				}
			}
			helpers.start(args, s.Projects)
			var absorbed, given map[string]bool
			if m := s.Projects.mixtureOf(args.Config, args.Rel); m != nil && m.into == s.Projects {
				absorbed, mixed = m.files, true
			} else if m != nil {
				given = m.files
			}
			helpers.absorb(args, absorbed)
			parseFile := helpers.take
			if s.Dotnet {
				seen := make(map[string]ParsedSource)
				parseFile = func(content []byte) ParsedSource {
					src, ok := seen[string(content)]
					if !ok {
						src = helpers.take(content)
						seen[string(content)] = src
					}
					return src
				}
			}
			dir := SingleDirSpec{
				MixedPackages: mixed,
				LanguageName:  s.LanguageName,
				LibraryKind:   s.LibraryKind,
				IsSource: func(name string) bool {
					if s.Projects.isTestModule(args.Config, args.Rel, name) {
						return false
					}
					return absorbed[name] || !given[name] && isSource(name) && !helpers.declared[name] && (!isTest(name) || helpers.in(name) || helpers.shared[name])
				},
				DirName:     DirTargetName,
				NameSuffix:  s.nameSuffix(args),
				Parse:       parseFile,
				MainRule:    s.MainRule,
				IsStdLib:    s.IsStdLib,
				Candidates:  s.Candidates,
				OrderSrcs:   s.OrderSrcs,
				MakeRule:    s.MakeRule,
				Android:     s.Android,
				Wrap:        WrapImportSet,
				Tests:       tests,
				SharedTests: helpers.shared,
				Binaries:    binaries,
				Parsed:      parsed,
				Friends:     s.Friends,
			}
			if !s.Dotnet {
				if s.Resources {
					noteSpringApplication(args, readParsed(args, slices.DeleteFunc(slices.Clone(args.RegularFiles), func(name string) bool { return !isSource(name) || isTest != nil && isTest(name) }), parseFile))
				}
				result := GenerateSingleDir(args, kinds, dir, rep)
				if s.Resources {
					failUnlockedRuntimeDeps(args, kinds, rep)
					addScannedLibraries(args, s.LibraryKind, result, parseFile)
				}
				for _, r := range result.Gen {
					if s.MavenLayout && (tests == nil || r.Kind() != tests.Kind) {
						placedJVMSources(args, s.LanguageName, r, compiled, parseFile, rep)
					}
					switch {
					case s.CommonSource != nil && r.Kind() == s.LibraryKind:
						s.setCommonSources(args, r)
					case tests == nil || r.Kind() != tests.Kind:
					case !placedJVMTests(args, s.LanguageName, r, parseFile, rep):
					case s.TestClass:
						setJVMRunner(args, r, testRunner(args.Config, As[junitUse](r.PrivateAttr(junitKey))))
					case len(s.SbtFrameworks) > 0:
						setJVMRunner(args, r, sbtRunner(args.Config, readParsed(args, r.AttrStrings("srcs"), parseFile), s.SbtFrameworks))
					}
					if isTest := tests != nil && r.Kind() == tests.Kind; s.Resources && (isTest || s.Binary && r.Kind() == s.MainRule) {
						addRuntimeLabels(args, r, isTest)
						addScannedLabels(args, r, isTest, readParsed(args, r.AttrStrings("srcs"), parseFile))
						if !isTest {
							noticeMissingStarters(args, r)
						}
					}
					if s.Processors && len(r.AttrStrings("srcs")) > 0 {
						var fromSources []string
						if s.SourcePlugins != nil {
							for _, source := range readParsed(args, r.AttrStrings("srcs"), parseFile) {
								fromSources = UnionStrings(fromSources, s.SourcePlugins(source.Imports))
							}
						}
						addPlugins(args, r, tests != nil && r.Kind() == tests.Kind, fromSources)
					}
					if s.OptIns != nil && len(r.AttrStrings("srcs")) > 0 {
						addOptIns(args, r, s.OptIns(args.Config, args.Rel, tests != nil && r.Kind() == tests.Kind))
					}
					if s.Resources && r.Kind() != s.MainRule {
						setResources(args, r, args.Rel)
					}
				}
				return result
			}
			dir, unread, readErr := dir.withGlobals(args)
			if readErr != nil {
				FailRead(rep.Fail, s.LanguageName, args.Rel, unread, readErr)
				return language.GenerateResult{}
			}
			shared := dir.Tests
			project := false
			var references []projectReference
			var testProjects []string
			if s.Projects != nil && s.Projects.IsRoot(args.Config, args.Rel) {
				var file string
				if references, file, readErr = s.Projects.references(args); readErr != nil {
					FailRead(rep.Fail, s.LanguageName, args.Rel, file, readErr)
					return language.GenerateResult{}
				}
				files, all := s.projectParsed(args, kinds, shared, parseFile)
				project = slices.ContainsFunc(all, ParsedSource.hasTests)
				testProjects = s.testProjects(args, kinds, shared, references)
				switch {
				case project:
					args.RegularFiles = files
					dir = dir.asProjectTest(shared, isSource)
					dir.Globals = nil
				case programProject(args.Config, args.Rel) && !slices.ContainsFunc(all, ParsedSource.usesTests):
					dir.IsSource, dir.Tests = isSource, nil
					dir = dir.asProjectProgram(s.MainRule)
				case !slices.ContainsFunc(all, ParsedSource.mayTest):
					dir.IsSource, dir.Tests = isSource, nil
				}
			}
			var replaced *replacedTest
			if s.Dotnet && !project && shared != nil && s.Projects != nil && s.Projects.IsRoot(args.Config, args.Rel) {
				if name, err := dirLibraryName(args, dir); err == nil {
					if replaced = lostProjectTest(args, kinds, shared.Kind, name); replaced != nil {
						args = WithoutRules(args, func(r *rule.Rule) bool { return r.Kind() == shared.Kind && r.Name() == name })
					}
				}
			}
			linked := s.linkedProjects(args, references)
			if s.Dotnet && dir.OrderSrcs != nil {
				listed := compileOrder(args)
				dir.OrderSrcs = projectOrdered(dir.OrderSrcs, listed)
				dir = listedOnly(args, dir, listed)
			}
			settings := projectSettings(args.Config, projectFiles(args))
			result := GenerateSingleDir(args, kinds, dir, rep)
			replaced.into(&result, s.LibraryKind)
			razor, unread, readErr := s.razorProject(args)
			if readErr != nil {
				FailRead(rep.Fail, s.LanguageName, args.Rel, unread, readErr)
				return language.GenerateResult{}
			}
			razorRule := s.razorRule(result.Gen)
			if razorRule == nil && len(razor.sources) > 0 {
				name, nameErr := dirLibraryName(args, dir)
				if nameErr != nil {
					rep.Fail(InPackage(args.Rel), "%s: %s: %v", s.LanguageName, args.Rel, nameErr)
					return language.GenerateResult{}
				}
				if s.lostProgram(args, name) {
					result.Empty = append(result.Empty, rule.NewRule(s.MainRule, name))
				}
				razorRule = rule.NewRule(s.LibraryKind, name)
				result.Gen = append(result.Gen, razorRule)
				result.Imports = append(result.Imports, dir.wrap(nil, nil, ImportScope{}))
				result.Empty = slices.DeleteFunc(result.Empty, func(r *rule.Rule) bool { return r.Kind() == s.LibraryKind && r.Name() == name })
			}
			for i, r := range result.Gen {
				set, ok := result.Imports[i].(ImportSet)
				if !ok {
					continue
				}
				sources := readParsed(args, r.AttrStrings("srcs"), parseFile)
				enclosing := enclosingNamespaces(sources)
				if r.Kind() == s.LibraryKind {
					enclosing = slices.DeleteFunc(enclosing, func(name string) bool {
						return !slices.ContainsFunc(references, func(reference projectReference) bool { return reference.name == name })
					})
				}
				set = set.WithOptional(enclosing...).WithOptional(set.ownRelative(ownNames(args, r.AttrStrings("srcs"), parseFile, identity))...)
				if s.External == "nuget" {
					set = set.WithOptional(packagedPlatformImports(args.Config, sources, s.IsStdLib)...)
				}
				if s.External == "nuget" {
					set = set.WithOptional(slices.DeleteFunc(slices.Clone(set.Names), func(name string) bool { return !isRuntimeExtension(name) })...)
				}
				set.Qualified = qualifiedNames(args, r.AttrStrings("srcs"), s.Mask)
				if s.Runtime != "" {
					set.Qualified = append(set.Qualified, s.Runtime)
					if locked := lockedPackage(args.Config, s.External, s.Runtime); len(locked) == 1 {
						set.Runtime = locked
					}
				}
				set.Projects = testProjects
				set.Linked = linked
				for _, reference := range references {
					set.Nearby = append(set.Nearby, reference.dir)
				}
				if len(testProjects) > 0 && r.Kind() != tests.Kind {
					r.SetAttr("testonly", true)
				}
				if r.Kind() == tests.Kind {
					if project {
						keepLibrarySettings(args, r, s.LibraryKind)
						if ShouldSetVisibility(args) {
							r.SetAttr("visibility", []string{"//visibility:public"})
						}
					}
					set = setDotnetRunner(args, r, set, sources)
				}
				if r.Kind() == s.MainRule && s.Projects != nil && s.Projects.IsRoot(args.Config, args.Rel) && ShouldSetVisibility(args) {
					r.SetAttr("visibility", []string{"//visibility:public"})
				}
				set.Web = s.setFramework(args, r, sources, settings.web)
				if ExistingRule(args.File, r.Kind(), r.Name()) == nil {
					set.Packages = settings.packages
				}
				if r == razorRule {
					set = razor.apply(args, r, set)
				}
				result.Imports[i] = set
			}
			if shared != nil {
				var tested []string
				for _, r := range result.Gen {
					if r.Kind() == shared.Kind {
						tested = append(tested, r.AttrStrings("srcs")...)
					}
				}
				s.requireTestFolders(args, shared.Kind, tested, parseFile, rep)
			}
			return result
		},
	}
	if s.Projects != nil && s.Projects.sets != nil && s.Projects.sets.TestRoots != nil {
		generate := spec.Generate
		spec.Generate = func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
			roots := s.Projects.joinedTests(args.Config, args.Rel)
			if roots == nil {
				return generate(args, kinds, rep)
			}
			main, test := splitJoinedTest(args, roots)
			result := generate(main, kinds, rep)
			test.OtherGen = slices.Concat(test.OtherGen, result.Gen)
			joined := s.generateJoinedTest(test, kinds, tests, roots, parse, rep)
			result.Gen = append(result.Gen, joined.Gen...)
			result.Imports = append(result.Imports, joined.Imports...)
			result.Empty = append(result.Empty, joined.Empty...)
			return result
		}
	}
	if tests != nil {
		if s.TestClass {
			spec.Kinds[tests.Kind] = LibraryKindInfo(testClassAttr, runnerAttr)
		} else if s.Dotnet {
			spec.Kinds[tests.Kind] = LibraryKindInfo(runnerAttr, frameworkAttr)
		} else if len(s.SbtFrameworks) > 0 {
			spec.Kinds[tests.Kind] = LibraryKindInfo(runnerAttr)
		} else {
			spec.Kinds[tests.Kind] = LibraryKindInfo()
		}
		spec.ExtraKinds = append(spec.ExtraKinds, tests.Kind)
		if s.BenchKind != "" {
			spec.Kinds[s.BenchKind] = LibraryKindInfo()
			spec.ExtraKinds = append(spec.ExtraKinds, s.BenchKind)
		}
	}
	if s.Binary {
		spec.Kinds[s.MainRule] = rule.KindInfo{
			NonEmptyAttrs:  map[string]bool{"main_class": true},
			MergeableAttrs: map[string]bool{"main_class": true, "runtime_deps": true},
		}
		spec.ExtraKinds = append(spec.ExtraKinds, s.MainRule)
	}
	if s.PluginKind != "" {
		spec.Kinds[s.PluginKind] = rule.KindInfo{
			NonEmptyAttrs:  map[string]bool{"deps": true},
			MergeableAttrs: map[string]bool{"deps": true},
		}
		spec.ExtraKinds = append(spec.ExtraKinds, s.PluginKind)
	}
	if s.CommonSource != nil {
		spec.Kinds[s.LibraryKind] = LibraryKindInfo(commonSourcesAttr)
		if tests != nil {
			spec.Kinds[tests.Kind] = LibraryKindInfo(append(slices.Collect(maps.Keys(spec.Kinds[tests.Kind].MergeableAttrs)), commonSourcesAttr)...)
		}
	}
	if s.Associates {
		spec.Kinds[s.LibraryKind].ResolveAttrs[associatesAttr] = true
		spec.Kinds[tests.Kind].ResolveAttrs[associatesAttr] = true
	}
	if s.LibraryKind == JavaLibraryKind {
		spec.Kinds[s.LibraryKind].NonEmptyAttrs[ResourcesAttr] = true
	}
	if s.Friends {
		spec.Kinds[s.LibraryKind] = LibraryKindInfo(friendsAttr, frameworkAttr)
	}
	if s.Binaries != nil {
		spec.Kinds[s.MainRule] = LibraryKindInfo(frameworkAttr)
		spec.ExtraKinds = append(spec.ExtraKinds, s.MainRule)
	}
	if s.Dotnet {
		spec.ProgramKind = s.MainRule
	}
	if s.ClassIDs {
		spec.Identity = identity
	}
	if s.PackageIDs {
		spec.PackageClass = identity
		spec.Source = func(path string) ([]string, SourceAPI, error) {
			src, ok := parsed[path]
			if ok {
				delete(parsed, path)
			} else {
				content, err := ReadOptionalText(path)
				if content == nil {
					return nil, SourceAPI{}, err
				}
				if isSource(path) {
					src = helpers.take(content)
				} else {
					src = jvmProject(absorbedLanguage).circles.take(content)
				}
				src = src.in(filepath.Dir(path))
			}
			if src.PackageErr != nil || src.Package == "" {
				return nil, src.API, nil
			}
			packages := src.Packages
			if len(packages) == 0 {
				packages = []string{src.Package}
			}
			ids := make([]string, 0, 2*len(packages))
			for _, pkg := range packages {
				ids = append(ids, pkg, pkg+"."+identity(filepath.Base(path)))
			}
			if src.Facade {
				ids = append(ids, src.Package+"."+cmp.Or(src.FacadeName, s.FileClass(stemOf(filepath.Base(path)))))
			}
			for _, name := range src.Definitions {
				ids = append(ids, src.Package+"."+name, src.Package+"."+name+definitionSuffix)
			}
			return ids, src.API, nil
		}
	}
	if foreign != nil {
		generate := spec.Generate
		spec.Generate = func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
			result := generate(args, kinds, rep)
			foreign.relabel(args.Config, rep.Fail, args.Rel, result)
			foreign.export(args, rep.Fail, &result)
			return result
		}
	}
	return spec
}

func (s ClassLangSpec) nameSuffix(args language.GenerateArgs) string {
	name, err := PackageTargetName(args)
	if err != nil {
		return ""
	}
	holds := func(r *rule.Rule) bool {
		return r.Name() == name && slices.ContainsFunc(s.Peers, func(peer string) bool { return r.Kind() == peer+"_library" })
	}
	if slices.ContainsFunc(args.OtherGen, holds) ||
		args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool { return holds(r) && HasSourceOnDisk(args, r) }) {
		return "_" + s.LanguageName
	}
	return ""
}

type orderSrcs = func(name string, sources []string, contents map[string][]byte, parsed map[string]ParsedSource) ([]string, error)

func listedOnly(args language.GenerateArgs, dir SingleDirSpec, listed map[string]int) SingleDirSpec {
	computed := func(include string) bool { return strings.ContainsAny(include, "*?$@;%") }
	if len(listed) == 0 || slices.ContainsFunc(slices.Collect(maps.Keys(listed)), computed) {
		return dir
	}
	keep := func(isSource func(string) bool) func(string) bool {
		return func(name string) bool {
			if !isSource(name) {
				return false
			}
			if listed[name] != 0 {
				return true
			}
			file := path.Join(args.Rel, name)
			NoticeSkippedFileOnce(file, file, "is in no target: its project file does not list it in a <Compile Include>")
			return false
		}
	}
	dir.IsSource = keep(dir.IsSource)
	if dir.Tests != nil {
		tests := *dir.Tests
		tests.IsSource = keep(tests.IsSource)
		dir.Tests = &tests
	}
	return dir
}

func projectOrdered(order orderSrcs, listed map[string]int) orderSrcs {
	return func(name string, sources []string, contents map[string][]byte, parsed map[string]ParsedSource) ([]string, error) {
		ordered, err := order(name, sources, contents, parsed)
		if !slices.ContainsFunc(sources, func(src string) bool { return listed[src] == 0 }) {
			ordered, err = slices.Clone(sources), nil
		}
		slices.SortStableFunc(ordered, func(a, b string) int { return listed[a] - listed[b] })
		return ordered, err
	}
}

func NewClassLang(s ClassLangSpec) *SingleLang { return NewSingleLang(s.Spec()) }

func placedJVMTests(args language.GenerateArgs, lang string, r *rule.Rule, parse func([]byte) ParsedSource, rep Reporter) bool {
	placed := true
	for _, src := range r.AttrStrings("srcs") {
		file := path.Join(args.Rel, src)
		if inMavenTestFolder(file) || inPlayFolder(args.Config, file, playTests) {
			continue
		}
		pkg := sourcePackage(args, src, parse)
		rep.Fail(InPackage(args.Rel), "%s: %s holds tests, and test files are under src/test/%s: %s", lang, file, lang, mavenTestMove(args.Config, file, pkg, lang))
		placed = false
	}
	return placed
}

func placedJVMSources(args language.GenerateArgs, lang string, r *rule.Rule, exts []string, parse func([]byte) ParsedSource, rep Reporter) {
	for _, src := range r.AttrStrings("srcs") {
		file := path.Join(args.Rel, src)
		if !HasExt(src, exts) || !IsFile(args.Config, file) || inMavenSourceFolder(file) || inPlayFolder(args.Config, file, playMain, playTests) {
			continue
		}
		pkg := sourcePackage(args, src, parse)
		rep.Fail(InPackage(args.Rel), "%s: %s is not in a source set, and sources are under src/<set>/%s: %s", lang, file, lang, mavenMainMove(args.Config, file, pkg, lang))
	}
}

func sourcePackage(args language.GenerateArgs, src string, parse func([]byte) ParsedSource) string {
	var pkg string
	for _, parsed := range readParsed(args, []string{src}, parse) {
		pkg = parsed.Package
	}
	return pkg
}

func (s ClassLangSpec) setCommonSources(args language.GenerateArgs, r *rule.Rule) {
	if s.CommonSource == nil {
		return
	}
	if shared := slices.DeleteFunc(r.AttrStrings("srcs"), func(src string) bool { return !s.CommonSource(args.Config, args.Rel, src) }); len(shared) > 0 {
		r.SetAttr(commonSourcesAttr, shared)
	}
}
