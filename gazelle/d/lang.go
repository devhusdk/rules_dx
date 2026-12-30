package d

import (
	"context"
	"fmt"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const languageName = "d"

const BinaryKind = "d_binary"

const TestKind = "d_test"

const unresolvedHint = "add a d_library whose srcs declare that module, or an exact # gazelle:resolve d <module> <label>"

var dKinds = map[string]rule.KindInfo{
	LibraryKind: {
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"deps":        true,
			"imports":     true,
			"srcs":        true,
			"string_srcs": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	},
}

func init() {
	dKinds[BinaryKind] = dKinds[LibraryKind]
	dKinds[TestKind] = dKinds[LibraryKind]
	kinds := []string{LibraryKind, BinaryKind, TestKind}
	common.RegisterWrittenAttr("versions", kinds, fromDubProject(func(d *dubConfig) []string { return d.project.Versions }))
	common.RegisterWrittenAttr("linkopts", kinds, fromDubProject((*dubConfig).linkopts))
}

type dubConfig struct {
	rel     string
	project *dubProject
	roots   []string
	err     error
}

func dubOf(c *config.Config) *dubConfig {
	cfg := common.As[*dubConfig](c.Exts[dubExt])
	return cfg
}

const dubExt = "d.dub"

func (d *dubConfig) linkopts() []string {
	var linkopts []string
	for _, lib := range d.project.Libs {
		linkopts = append(linkopts, "-l"+lib)
	}
	return linkopts
}

func fromDubProject(derive func(d *dubConfig) []string) func(language.GenerateArgs, *rule.Rule, build.Expr) bool {
	return func(args language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		d := dubOf(args.Config)
		if d == nil {
			return false
		}
		if _, under := d.importRootOf(args.Rel); !under {
			return false
		}
		list := derive(d)
		return len(list) > 0 && common.SameExpr(value, rule.ExprFromValue(list))
	}
}

func (d *dubConfig) apply(rel string, rules []*rule.Rule) {
	if _, under := d.importRootOf(rel); !under {
		return
	}
	linkopts := d.linkopts()
	for _, r := range rules {
		if len(d.project.Versions) > 0 {
			r.SetAttr("versions", d.project.Versions)
		}
		if len(linkopts) > 0 {
			r.SetAttr("linkopts", linkopts)
		}
	}
}

func configureDub(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
	manifest := path.Join(rel, common.ManifestName("dub"))
	if !common.IsFile(c, manifest) {
		return
	}
	cfg := &dubConfig{rel: rel}
	c.Exts[dubExt] = cfg
	var project *dubProject
	cfg.err = common.ReadManifest(c.RepoRoot, manifest, func(content []byte) (err error) {
		project, err = parseDubProject(content)
		return err
	})
	if project == nil {
		return
	}
	cfg.project = project
	if len(project.uncarried) > 0 {
		common.NoticeSkippedFile(manifest, fmt.Sprintf("sets %s, which generated rules do not carry: set the matching dopts, linkopts or versions on them", strings.Join(project.uncarried, " and ")))
	}
	for _, root := range project.Roots(filepath.Join(c.RepoRoot, filepath.FromSlash(rel))) {
		cfg.roots = append(cfg.roots, path.Join(rel, root))
	}
}

func (d *dubConfig) importRootOf(rel string) (string, bool) {
	if d == nil {
		return "", false
	}
	for _, root := range d.roots {
		if rel == root || strings.HasPrefix(rel, root+"/") {
			return root, true
		}
	}
	return "", false
}

type dLang struct {
	*common.SingleLang
	declared map[string]string
}

func NewLanguage() language.Language {
	l := &dLang{declared: make(map[string]string)}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          dKinds,
		ExtraKinds:     []string{BinaryKind, TestKind},
		External:       "dub",
		ConfigureExt:   configureDub,
		DefsPackage:    "d:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: isSupported,
		IsStdLib:       IsStdLib,
		UnresolvedHint: unresolvedHint,
		Generate:       l.generateRules,
	})
	return l
}

func (l *dLang) Before(ctx context.Context) {
	clear(l.declared)
	l.SingleLang.Before(ctx)
}

func (l *dLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind || f == nil {
		return nil
	}
	var specs []resolve.ImportSpec
	seen := make(map[string]bool)
	for _, src := range common.LocalSources(f, r, "srcs") {
		if !isSupported(src) {
			continue
		}
		declared, ok := l.declaredModule(f, src)
		if !ok {
			continue
		}
		module, err := ModuleOf(f.Pkg, src, declared)
		if err != nil || seen[module] {
			continue
		}
		seen[module] = true
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: module})
	}
	return l.Indexed(r, f, specs)
}

func (l *dLang) declaredModule(f *rule.File, src string) (string, bool) {
	file := filepath.Join(filepath.Dir(f.Path), filepath.FromSlash(src))
	if module, ok := l.declared[file]; ok {
		delete(l.declared, file)
		return module, true
	}
	content, err := common.ReadOptional(file)
	if err != nil {
		l.FailRead(f.Pkg, src, err)
	}
	if content == nil {
		return "", false
	}
	info, err := Analyze(content)
	return info.Module, err == nil
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func DirTargetName(dir string) (string, error) { return common.DirTargetName(dir) }

type dirSources struct {
	dir      string
	files    map[string]readResult
	analyses map[string]analysis
}

type readResult struct {
	content []byte
	err     error
}

type analysis struct {
	info Info
	err  error
}

func newDirSources(dir string) *dirSources {
	return &dirSources{dir: dir, files: map[string]readResult{}, analyses: map[string]analysis{}}
}

func (s *dirSources) read(file string) ([]byte, error) {
	r, ok := s.files[file]
	if !ok {
		r.content, r.err = common.ReadSource(filepath.Join(s.dir, file))
		s.files[file] = r
	}
	return r.content, r.err
}

func (s *dirSources) analyze(content []byte) (Info, error) {
	a, ok := s.analyses[string(content)]
	if !ok {
		a.info, a.err = Analyze(content)
		s.analyses[string(content)] = a
	}
	return a.info, a.err
}

func (s *dirSources) declaredModules(into map[string]string) {
	for file, r := range s.files {
		if r.err != nil {
			continue
		}
		if a, ok := s.analyses[string(r.content)]; ok && a.err == nil {
			into[filepath.Join(s.dir, file)] = a.info.Module
		}
	}
}

func writtenTestSources(args language.GenerateArgs) map[string]bool {
	owners := common.FileOwners(args, dKinds)
	libraries := owners.Where(func(o common.Owner) bool { return o.Kind == LibraryKind })
	written := owners.Where(func(o common.Owner) bool { return o.Ours() && o.Kind == TestKind })
	maps.DeleteFunc(written, func(src string, _ bool) bool {
		return libraries[src] || !common.IsTestSource(src, SupportedExts, []string{"_test"})
	})
	return written
}

func (l *dLang) generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	dub := dubOf(args.Config)
	if dub != nil && dub.err != nil && slices.ContainsFunc(args.RegularFiles, isSupported) {
		rep.Fail(common.InPackage(dub.rel), "d: %v", dub.err)
		return language.GenerateResult{}
	}
	args, _, joined := sourceRoots.Join(args, kinds, languageName, rep)
	if !joined {
		return language.GenerateResult{}
	}
	srcs := newDirSources(args.Dir)
	defer srcs.declaredModules(l.declared)
	res := generateDir(args, kinds, rep, srcs)
	if rep.Failed() {
		return res
	}
	res = addTest(args, kinds, res, srcs)
	dubOf(args.Config).apply(args.Rel, res.Gen)
	return res
}

func addTest(args language.GenerateArgs, kinds map[string]rule.KindInfo, res language.GenerateResult, srcs *dirSources) language.GenerateResult {
	desired := make(map[string]bool)
	untested := func(*rule.Rule) bool { return false }
	if len(res.Gen) > 0 && res.Gen[0].Kind() == LibraryKind {
		untested = testOfOnly(args, res.Gen[0])
		libImports, _ := common.UnwrapImportSet(res.Imports[0])
		if test, imports := libraryTest(args, res.Gen[0], libImports, srcs); test != nil {
			res.Gen = append(res.Gen, test)
			res.Imports = append(res.Imports, common.WrapImportSet(imports))
			desired[test.Name()] = true
		}
	}
	res.Empty = slices.DeleteFunc(res.Empty, func(r *rule.Rule) bool {
		return r.Kind() == TestKind && (desired[r.Name()] || !strings.HasSuffix(r.Name(), "_test")) ||
			r.Kind() == BinaryKind && !generatedBinary(args.File, r.Name())
	})
	lost := common.LostPackageBinary(args, kinds, BinaryKind, isSupported, func() (string, error) { return common.PackageTargetName(args) })
	return common.MergeStaleOwned(args, res, kinds, func(r *rule.Rule) bool {
		return untested(r) || lost(r) && !generatedBinary(args.File, r.Name())
	})
}

func testOfOnly(args language.GenerateArgs, lib *rule.Rule) func(*rule.Rule) bool {
	srcs := lib.AttrStrings("srcs")
	return func(r *rule.Rule) bool {
		return r.Kind() == TestKind && r.Name() == testName(lib) &&
			!slices.ContainsFunc(common.ListedFiles(args, r, "srcs"), func(src string) bool {
				return !slices.Contains(srcs, src) && common.IsFile(args.Config, path.Join(args.Rel, src))
			})
	}
}

func testName(lib *rule.Rule) string { return lib.Name() + "_test" }

func generatedBinary(file *rule.File, name string) bool {
	existing := common.ExistingRule(file, BinaryKind, name)
	if existing == nil {
		return false
	}
	_, shaped := common.BinarySource(file, existing)
	return shaped
}

func libraryTest(args language.GenerateArgs, lib *rule.Rule, imports []string, srcs *dirSources) (*rule.Rule, []string) {
	own := make(map[string]bool)
	tested := false
	for _, src := range lib.AttrStrings("srcs") {
		content, err := srcs.read(src)
		if err != nil {
			continue
		}
		info, err := srcs.analyze(content)
		if err != nil {
			continue
		}
		tested = tested || info.HasUnittest
		if module, moduleErr := ModuleOf(args.Rel, src, info.Module); moduleErr == nil {
			own[module] = true
		}
	}
	if !tested {
		return nil, nil
	}
	test := rule.NewRule(TestKind, testName(lib))
	for _, attr := range []string{"srcs", "imports"} {
		if v := lib.AttrStrings(attr); len(v) > 0 {
			test.SetAttr(attr, v)
		}
	}
	entries := common.NewEntries(args, dKinds)
	files := lib.AttrStrings("string_srcs")
	owns := common.OwnsFileRef(lib.AttrStrings("srcs"))
	inherited := lib.Attr("string_srcs")
	if old := entries.Existing(lib); old != nil && old.Attr("string_srcs") != nil {
		inherited = old.Attr("string_srcs")
		if !common.KeptAttr(old, "string_srcs") {
			inherited = entries.Merge(inherited, files, owns)
		}
	}
	entries.SetInherited(test, "string_srcs", inherited, files, owns)
	var external []string
	for _, imp := range imports {
		if !own[imp] {
			external = append(external, imp)
		}
	}
	return test, external
}

func generateDir(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter, srcs *dirSources) language.GenerateResult {
	root := "."
	dub := dubOf(args.Config)
	dubRoot, underDub := dub.importRootOf(args.Rel)
	tests := writtenTestSources(args)
	executable := dubRoot == args.Rel && underDub && dub.project.TargetType == "executable"
	isBinary := false
	var binaries *common.BinarySpec
	if !executable {
		binaries = &common.BinarySpec{Make: func(r *rule.Rule, _ common.ExistingBinary, src string, content []byte, _ common.ParsedSource) error {
			info, err := srcs.analyze(content)
			if err != nil {
				return err
			}
			if _, err = ModuleOf(args.Rel, src, info.Module); err != nil {
				return err
			}
			if importRoot, rootErr := ImportRoot(args.Rel, src, info.Module); rootErr == nil && importRoot != "." {
				r.SetAttr("imports", []string{importRoot})
			}
			return trackStringImports(args, r, map[string][]byte{src: content}, srcs)
		}}
	}
	return common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource: func(file string) bool {
			if !isSupported(file) || tests[file] {
				return false
			}
			content, err := srcs.read(file)
			return err != nil || !IsForeign(content)
		},
		DirName: DirTargetName,
		DefinesMain: func(content []byte) bool {
			info, err := srcs.analyze(content)
			if err != nil {
				return false
			}
			isBinary = isBinary || executable && info.DefinesMain
			return info.DefinesMain && !executable
		},
		MainRule: BinaryKind,
		ParseImports: func(content []byte) []string {
			info, err := srcs.analyze(content)
			if err != nil {
				return nil
			}
			return info.Imports
		},
		Binaries: binaries,
		IsStdLib: IsStdLib,
		OrderSrcs: func(_ string, sources []string, contents map[string][]byte, _ map[string]common.ParsedSource) ([]string, error) {
			declared := make(map[string]string, len(sources))
			for _, src := range sources {
				info, err := srcs.analyze(contents[src])
				if err != nil {
					return nil, fmt.Errorf("%s: %v; fix it, or write this d_library by hand and add # gazelle:exclude %s", src, err, src)
				}
				declared[src] = info.Module
			}
			var err error
			root, err = PackageRoot(args.Rel, declared)
			if err == nil && underDub {
				err = checkDubRoot(args.Rel, dubRoot, root)
			}
			return sources, err
		},
		Extend: func(r *rule.Rule, _ []string, contents map[string][]byte) error {
			if root != "." {
				r.SetAttr("imports", []string{root})
			}
			if isBinary {
				r.SetKind(BinaryKind)
			}
			return trackStringImports(args, r, contents, srcs)
		},
		Wrap: common.WrapImportSet,
	}, rep)
}

func checkDubRoot(rel, dubRoot, root string) error {
	want := "."
	if up := strings.Count(strings.TrimPrefix(rel, dubRoot), "/"); up > 0 {
		want = strings.TrimSuffix(strings.Repeat("../", up), "/")
	}
	if root != want {
		return fmt.Errorf("modules here need import root %q but the dub manifest puts the import root at %s; fix the module declarations or importPaths there", root, dubRoot)
	}
	return nil
}

func trackStringImports(args language.GenerateArgs, r *rule.Rule, contents map[string][]byte, srcs *dirSources) error {
	entries := common.NewEntries(args, dKinds)
	if entries.Kept(r, "string_srcs") {
		return nil
	}
	binary := r.Kind() == BinaryKind
	refs := make(map[string][]string, len(contents))
	for _, src := range slices.Sorted(maps.Keys(contents)) {
		info, err := srcs.analyze(contents[src])
		if err == nil && !binary {
			err = info.StringImportErr
		}
		if err != nil {
			return fmt.Errorf("%s: %v; use a string literal or write this %s by hand and add # gazelle:exclude", src, err, r.Kind())
		}
		refs[src] = info.StringImports
		if binary {
			refs[src] = slices.DeleteFunc(slices.Clone(info.StringImports), func(ref string) bool { return strings.ContainsAny(path.Clean(ref), "/\\") })
		}
	}
	if err := entries.SetFileRefs(r, "string_srcs", nil, refs, nil); err != nil {
		if hinted := dubStringImport(args, r.Kind(), refs); hinted != nil {
			return hinted
		}
		return err
	}
	return nil
}

func dubStringImport(args language.GenerateArgs, kind string, refs map[string][]string) error {
	dub := dubOf(args.Config)
	if dub == nil || dub.project == nil {
		return nil
	}
	dirs := dub.project.StringImportPaths
	if len(dirs) == 0 {
		dirs = []string{"views"}
	}
	for _, src := range slices.Sorted(maps.Keys(refs)) {
		for _, raw := range refs[src] {
			if slices.Contains(args.RegularFiles, path.Join(path.Dir(src), raw)) {
				continue
			}
			for _, dir := range dirs {
				if found := path.Join(dub.rel, dir, raw); common.IsFile(args.Config, found) {
					return fmt.Errorf("%s reads %q from the DUB string import path at %s, which generation does not support; write this %s by hand and add # gazelle:exclude", src, raw, found, kind)
				}
			}
		}
	}
	return nil
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(sourceRoots)
}
