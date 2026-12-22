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
}

type dubConfig struct {
	rel     string
	project *dubProject
	roots   []string
	err     error
}

func dubOf(c *config.Config) *dubConfig {
	cfg, _ := c.Exts[dubExt].(*dubConfig)
	return cfg
}

const dubExt = "d.dub"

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
		module, err := ModuleOf(f.Pkg, path.Base(src), declared)
		if err != nil || seen[module] {
			continue
		}
		seen[module] = true
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: module})
	}
	return specs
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

func (l *dLang) generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	dub := dubOf(args.Config)
	if dub != nil && dub.err != nil && slices.ContainsFunc(args.RegularFiles, isSupported) {
		rep.Fail(common.InPackage(dub.rel), "d: %v", dub.err)
		return language.GenerateResult{}
	}
	dubRoot, underDub := dub.importRootOf(args.Rel)
	srcs := newDirSources(args.Dir)
	defer srcs.declaredModules(l.declared)
	var mains map[string][]byte
	if !(dubRoot == args.Rel && underDub && dub.project.TargetType == "executable") {
		mains = mainFiles(args, srcs)
	}
	res := generateDir(args, kinds, rep, mains, srcs)
	if rep.Failed() {
		return res
	}
	return addBinariesAndTest(args, res, mains, srcs, rep)
}

func mainFiles(args language.GenerateArgs, srcs *dirSources) map[string][]byte {
	mains := make(map[string][]byte)
	for _, file := range args.RegularFiles {
		if !isSupported(file) {
			continue
		}
		content, err := srcs.read(file)
		if err != nil || IsForeign(content) {
			continue
		}
		if info, _ := srcs.analyze(content); info.DefinesMain {
			mains[file] = content
		}
	}
	return mains
}

func addBinariesAndTest(args language.GenerateArgs, res language.GenerateResult, mains map[string][]byte, srcs *dirSources, rep common.Reporter) language.GenerateResult {
	var lib *rule.Rule
	var libImports []string
	if len(res.Gen) > 0 {
		lib = res.Gen[0]
		libImports, _ = common.UnwrapImportSet(res.Imports[0])
	}
	desired := make(map[string]bool)
	for _, file := range slices.Sorted(maps.Keys(mains)) {
		info, err := srcs.analyze(mains[file])
		var root string
		if err == nil {
			root, err = ImportRoot(args.Rel, file, info.Module)
		}
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "d: %s: %s: %v", args.Rel, file, err)
			return language.GenerateResult{}
		}
		r := rule.NewRule(BinaryKind, stem(file))
		r.SetAttr("srcs", []string{file})
		if root != "." {
			r.SetAttr("imports", []string{root})
		}
		if lib != nil {
			r.SetAttr("deps", []string{":" + lib.Name()})
		}
		res.Gen = append(res.Gen, r)
		res.Imports = append(res.Imports, common.WrapImportSet(info.Imports))
		desired[BinaryKind+"\x00"+r.Name()] = true
	}
	if lib != nil && lib.Kind() == LibraryKind {
		if test, imports := libraryTest(args, lib, libImports, srcs); test != nil {
			res.Gen = append(res.Gen, test)
			res.Imports = append(res.Imports, common.WrapImportSet(imports))
			desired[TestKind+"\x00"+test.Name()] = true
		}
	}
	res.Empty = keepStale(args.File, res.Empty, desired)
	return res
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
		if module, err := ModuleOf(args.Rel, path.Base(src), info.Module); err == nil {
			own[module] = true
		}
	}
	if !tested {
		return nil, nil
	}
	test := rule.NewRule(TestKind, lib.Name()+"_test")
	common.SizeSmall(test)
	for _, attr := range []string{"srcs", "imports", "string_srcs"} {
		if v := lib.AttrStrings(attr); len(v) > 0 {
			test.SetAttr(attr, v)
		}
	}
	var external []string
	for _, imp := range imports {
		if !own[imp] {
			external = append(external, imp)
		}
	}
	return test, external
}

func keepStale(build *rule.File, empty []*rule.Rule, desired map[string]bool) []*rule.Rule {
	var kept []*rule.Rule
	for _, r := range empty {
		if desired[r.Kind()+"\x00"+r.Name()] {
			continue
		}
		if (r.Kind() == BinaryKind || r.Kind() == TestKind) && !generatedShape(build, r) {
			continue
		}
		kept = append(kept, r)
	}
	return kept
}

func generatedShape(build *rule.File, r *rule.Rule) bool {
	if build == nil {
		return false
	}
	for _, existing := range build.Rules {
		if existing.Kind() != r.Kind() || existing.Name() != r.Name() {
			continue
		}
		if r.Kind() == TestKind {
			return strings.HasSuffix(r.Name(), "_test")
		}
		srcs := existing.AttrStrings("srcs")
		return len(srcs) == 1 && stem(srcs[0]) == r.Name()
	}
	return false
}

func generateDir(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter, mains map[string][]byte, srcs *dirSources) language.GenerateResult {
	root := "."
	dub := dubOf(args.Config)
	dubRoot, underDub := dub.importRootOf(args.Rel)
	binary, isBinary := dubRoot == args.Rel && underDub && dub.project.TargetType == "executable", false
	return common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource: func(file string) bool {
			if !isSupported(file) || mains[file] != nil {
				return false
			}
			content, err := srcs.read(file)
			return err != nil || !IsForeign(content)
		},
		DirName: DirTargetName,
		DefinesMain: func(content []byte) bool {
			if info, _ := srcs.analyze(content); !info.DefinesMain {
				return false
			}
			if binary {
				isBinary = true
				return false
			}
			return true
		},
		MainRule:   "d_binary",
		MainPhrase: "sources with a main function",
		ParseImports: func(content []byte) []string {
			info, _ := srcs.analyze(content)
			return info.Imports
		},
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
		Extend: func(r *rule.Rule, files []string, contents map[string][]byte) error {
			if root != "." {
				r.SetAttr("imports", []string{root})
			}
			if isBinary {
				r.SetKind(BinaryKind)
			}
			return trackStringImports(r, files, contents, args.File, srcs)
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

func trackStringImports(r *rule.Rule, files []string, contents map[string][]byte, build *rule.File, srcs *dirSources) error {
	tracked := make(map[string]bool)
	for _, src := range r.AttrStrings("srcs") {
		tracked[src] = true
	}
	present := make(map[string]bool, len(files))
	for _, file := range files {
		present[file] = true
	}
	genOuts := common.GenruleOutputs(build)
	sources := slices.Sorted(maps.Keys(contents))
	extra := make(map[string]bool)
	for _, src := range sources {
		info, err := srcs.analyze(contents[src])
		if err == nil {
			err = info.StringImportErr
		}
		if err != nil {
			return fmt.Errorf("%s: %v; use a string literal or write this d_library by hand and add # gazelle:exclude", src, err)
		}
		for _, raw := range info.StringImports {
			ref := path.Clean(raw)
			switch {
			case strings.ContainsAny(ref, "/\\"):
				return fmt.Errorf("%s reads %q outside this directory; move it here or write this d_library by hand and add # gazelle:exclude", src, raw)
			case tracked[ref]:
			case genOuts[ref], present[ref]:
				extra[ref] = true
			default:
				return fmt.Errorf("%s reads %q, which is missing from this directory and is not a genrule output here", src, raw)
			}
		}
	}
	for _, old := range existingStringSrcs(build, r.Name()) {
		if !tracked[old] && (present[old] || genOuts[old] || strings.Contains(old, ":")) {
			extra[old] = true
		}
	}
	if len(extra) == 0 {
		return nil
	}
	r.SetAttr("string_srcs", slices.Sorted(maps.Keys(extra)))
	return nil
}

func existingStringSrcs(build *rule.File, name string) []string {
	if build == nil {
		return nil
	}
	for _, r := range build.Rules {
		if r.Kind() == LibraryKind && r.Name() == name {
			return r.AttrStrings("string_srcs")
		}
	}
	return nil
}

func init() { common.RegisterLanguage(NewLanguage) }
