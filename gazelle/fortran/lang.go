package fortran

import (
	"path/filepath"
	"slices"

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
		facts := d.facts(content)
		for _, ref := range facts.includes {
			d.included[filepath.Clean(ref.name)] = true
		}
		d.uses[name] = facts.uses
		d.helpers[name] = IsTestSource(name) && len(facts.modules) > 0 && !facts.program
	}
	return d
}

func (d *directory) facts(content []byte) fileFacts {
	key := string(content)
	facts, ok := d.parsed[key]
	if !ok {
		var err error
		facts, err = analyze(d.args.Dir, content, d.fixed[key])
		if err != nil {
			d.rep.Fail(common.InPackage(d.args.Rel), "%s: %s: %v", languageName, d.args.Rel, err)
		}
		d.parsed[key] = facts
	}
	return facts
}

func (d *directory) isTest(name string) bool {
	return IsTestSource(name) && !d.helpers[name] && !d.included[name]
}

func (d *directory) isSource(name string) bool {
	return isSupported(name) && !d.isTest(name) && !d.included[name]
}

func (d *directory) setOptionalImports(result language.GenerateResult) {
	for i, r := range result.Gen {
		modules, ok := common.UnwrapImportSet(result.Imports[i])
		if !ok {
			continue
		}
		srcs := r.AttrStrings("srcs")
		refs := make([]common.ImportRef, 0, len(modules))
		for _, name := range modules {
			required := slices.ContainsFunc(srcs, func(src string) bool { return slices.Contains(d.uses[src], reference{name: name}) })
			refs = append(refs, common.ImportRef{Spec: name, Root: name, Optional: !required})
		}
		result.Imports[i] = common.WrapRefImportSet(refs)
	}
}

func (d *directory) setHeaders(r *rule.Rule, contents map[string][]byte) error {
	entries := common.NewEntries(d.args, fortranKinds)
	refs := make(map[string][]string, len(contents))
	for src, content := range contents {
		refs[src] = slices.DeleteFunc(names(d.facts(content).includes), entries.Gone)
	}
	return entries.SetFileRefs(r, "hdrs", nil, refs)
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	d := readDirectory(args, rep)
	result := common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		OwnsByName:   true,
		IsSource:     d.isSource,
		DirName:      common.DirTargetName,
		DefinesMain:  func(content []byte) bool { return d.facts(content).program },
		ParseImports: func(content []byte) []string { return names(d.facts(content).uses) },
		MainRule:     BinaryKind,
		Binaries: &common.BinarySpec{
			Make: func(r *rule.Rule, _ common.ExistingBinary, src string, content []byte, _ common.ParsedSource) error {
				return d.setHeaders(r, map[string][]byte{src: content})
			},
		},
		Extend: func(r *rule.Rule, _ []string, contents map[string][]byte) error { return d.setHeaders(r, contents) },
		Wrap:   common.WrapImportSet,
		Tests: &common.TestSpec{
			Kind:     TestKind,
			IsSource: d.isTest,
			Name:     func(src string) (string, error) { return common.SnakeName(src, SupportedExts) },
			Make: func(name, src string, content []byte, _ common.ParsedSource) (*rule.Rule, error) {
				r := rule.NewRule(TestKind, name)
				r.SetAttr("srcs", []string{src})
				return r, d.setHeaders(r, map[string][]byte{src: content})
			},
		},
	}, rep)
	d.setOptionalImports(result)
	return result
}

func init() { common.RegisterLanguage(NewLanguage) }
