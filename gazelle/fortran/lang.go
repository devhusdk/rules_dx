package fortran

import (
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	languageName = "fortran"
	ecosystem    = "fpm"
)

var fortranKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo("hdrs"),
	BinaryKind:  common.LibraryKindInfo("hdrs"),
	TestKind:    common.LibraryKindInfo("hdrs"),
}

func NewLanguage() language.Language {
	return common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          fortranKinds,
		ExtraKinds:     []string{BinaryKind, TestKind},
		DefsPackage:    "fortran:defs.bzl",
		ImportAttr:     "srcs",
		QualifiedIDs:   declaredModules,
		IsImportSource: isSupported,
		External:       ecosystem,
		MissingExternalHint: func(*config.Config, string, string) string {
			return "add the fpm package that provides it to " + common.ManifestName(ecosystem)
		},
		UnresolvedHint: "add a fortran_library that defines the module or an exact # gazelle:resolve fortran mapping",
		Generate:       generateRules,
	})
}

func declaredModules(path string) ([]string, error) {
	facts, err := readFacts(filepath.Dir(path), filepath.Base(path))
	return facts.modules, err
}

type directory struct {
	args     language.GenerateArgs
	rep      common.Reporter
	fixed    map[string]bool
	parsed   map[string]fileFacts
	included map[string]bool
	helpers  map[string]bool
	uses     map[string][]reference
	programs map[string]bool
}

func readDirectory(args language.GenerateArgs, rep common.Reporter) *directory {
	d := &directory{
		args:     args,
		rep:      rep,
		fixed:    make(map[string]bool),
		parsed:   make(map[string]fileFacts),
		included: make(map[string]bool),
		helpers:  make(map[string]bool),
		uses:     make(map[string][]reference),
	}
	tests := d.written(TestKind)
	d.programs = d.written(BinaryKind)
	maps.DeleteFunc(d.programs, func(src string, _ bool) bool { return tests[src] })
	var testPrograms []string
	for _, name := range args.RegularFiles {
		if !isSupported(name) {
			continue
		}
		content, err := common.ReadOptional(filepath.Join(args.Dir, name))
		if err != nil {
			continue
		}
		if isFixedForm(name) {
			d.fixed[string(content)] = true
		}
		facts := d.facts(path.Dir(name), content)
		for _, ref := range facts.includes {
			d.included[path.Join(path.Dir(name), ref.name)] = true
		}
		d.uses[name] = facts.uses
		d.helpers[name] = !facts.program && (len(facts.modules) > 0 || !IsTestSource(name))
		if facts.program && !tests[name] && d.isTest(name) {
			testPrograms = append(testPrograms, name)
		}
	}
	d.addNestedIncludes()
	if len(testPrograms) > 0 {
		d.addListedPrograms(testPrograms)
	}
	return d
}

func (d *directory) addNestedIncludes() {
	for _, include := range slices.Sorted(maps.Keys(d.included)) {
		if !strings.Contains(include, "/") || slices.Contains(d.args.RegularFiles, include) {
			continue
		}
		if info, err := os.Stat(filepath.Join(d.args.Dir, filepath.FromSlash(include))); err == nil && info.Mode().IsRegular() {
			d.args.RegularFiles = append(slices.Clip(d.args.RegularFiles), include)
		}
	}
}

func (d *directory) addListedPrograms(files []string) {
	listed, err := listedPrograms(d.args.Config, d.args.Rel)
	if err != nil {
		common.FailManifest(d.rep, err)
	}
	for _, name := range files {
		if listed[path.Join(d.args.Rel, name)] {
			d.programs[name] = true
		}
	}
}

func (d *directory) written(kind string) map[string]bool {
	files := make(map[string]bool)
	if d.args.File == nil {
		return files
	}
	for _, r := range d.args.File.Rules {
		if r.Kind() == kind {
			for _, src := range common.LocalSources(d.args.File, r, "srcs") {
				files[src] = true
			}
		}
	}
	return files
}

func (d *directory) facts(dir string, content []byte) fileFacts {
	key := string(content)
	facts, ok := d.parsed[key]
	if !ok {
		var err error
		facts, err = analyze(filepath.Join(d.args.Dir, filepath.FromSlash(dir)), content, d.fixed[key])
		if err != nil {
			d.rep.Fail(common.InPackage(d.args.Rel), "%s: %s: %v", languageName, d.args.Rel, err)
		}
		d.parsed[key] = facts
	}
	return facts
}

func (d *directory) isTest(name string) bool {
	named := IsTestSource(name) || isSupported(name) && inTestDir(d.args.Rel)
	return named && !d.programs[name] && !d.helpers[name] && !d.included[name]
}

func (d *directory) isSource(name string) bool {
	return isSupported(name) && !d.isTest(name) && !d.included[name]
}

func (d *directory) wrapImports(srcs, modules []string) any {
	refs := make([]common.ImportRef, 0, len(modules))
	for _, name := range modules {
		required := slices.ContainsFunc(srcs, func(src string) bool { return slices.Contains(d.uses[src], reference{name: name}) })
		refs = append(refs, common.ImportRef{Spec: name, Root: name, Optional: !required})
	}
	return common.WrapRefImportSet(refs)
}

func (d *directory) setHeaders(r *rule.Rule, contents map[string][]byte) error {
	entries := common.NewEntries(d.args, fortranKinds)
	refs := make(map[string][]string, len(contents))
	for src, content := range contents {
		dir := path.Dir(src)
		refs[src] = slices.DeleteFunc(names(d.facts(dir, content).includes), func(name string) bool {
			return entries.Gone(path.Join(dir, name))
		})
	}
	return entries.SetFileRefs(r, "hdrs", nil, refs, nil)
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	args, _, joined := sourceRoots.Join(args, kinds, languageName, rep)
	if !joined {
		return language.GenerateResult{}
	}
	d := readDirectory(args, rep)
	return common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource:     d.isSource,
		DirName:      common.DirTargetName,
		DefinesMain:  func(content []byte) bool { return d.facts(".", content).program },
		ParseImports: func(content []byte) []string { return names(d.facts(".", content).uses) },
		MainRule:     BinaryKind,
		Binaries: &common.BinarySpec{
			Make: func(r *rule.Rule, _ common.ExistingBinary, src string, content []byte, _ common.ParsedSource) error {
				return d.setHeaders(r, map[string][]byte{src: content})
			},
		},
		Extend:    func(r *rule.Rule, _ []string, contents map[string][]byte) error { return d.setHeaders(r, contents) },
		WrapFiles: d.wrapImports,
		Tests: &common.TestSpec{
			Kind:     TestKind,
			IsSource: d.isTest,
			Name:     testName,
			Make: func(name, src string, content []byte, _ common.ParsedSource) (*rule.Rule, error) {
				r := rule.NewRule(TestKind, name)
				r.SetAttr("srcs", []string{src})
				return r, d.setHeaders(r, map[string][]byte{src: content})
			},
		},
	}, rep)
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(sourceRoots)
}
