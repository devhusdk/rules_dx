package common

import (
	"errors"
	"path"
	"path/filepath"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type JSSource struct {
	Name  string
	Src   string
	Test  bool
	Entry bool
	Refs  []ImportRef
}

type JSNaming struct {
	Language   string
	TargetName func(src string) (string, error)
	IsTest     func(src string) bool
	IsEntry    func(src string) bool
	CanRun     func(src string) bool
}

func ReadJSSources(args language.GenerateArgs, naming JSNaming, srcs []string, rep Reporter) []JSSource {
	var sources []JSSource
	for _, src := range srcs {
		content, err := ReadSource(filepath.Join(args.Dir, src))
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: read %s: %v", naming.Language, args.Rel, src, err)
			continue
		}
		name, err := naming.TargetName(src)
		if err != nil {
			rep.Fail(InPackage(args.Rel), "%s: %s: %v", naming.Language, args.Rel, err)
			continue
		}
		entry, err := naming.isProgram(args, src, content)
		if err != nil {
			FailManifest(rep, err)
			return nil
		}
		sources = append(sources, JSSource{
			Name:  name,
			Src:   src,
			Test:  naming.IsTest(src),
			Entry: entry,
			Refs:  JSImportRefs(ParseSourceImportRefs(src, content, path.Join(args.Rel, path.Dir(src)))),
		})
	}
	return sources
}

type JestTests struct {
	args         language.GenerateArgs
	kind         string
	customRunner map[string]bool
	setup        *JestSetup
}

func NewJestTests(args language.GenerateArgs, kind string) *JestTests {
	return &JestTests{args: args, kind: kind, customRunner: CustomRunnerTests(args.File, args.OtherGen, kind, "jest")}
}

func (t *JestTests) HasCustomRunner(source JSSource) bool { return t.customRunner[source.Name] }

func (t *JestTests) Rule(source JSSource, languageName string, rep Reporter) (*rule.Rule, bool) {
	if t.setup == nil {
		setup, err := NewJestSetup(t.args.Config, t.args.Rel)
		if err != nil {
			if manifest := (*ManifestError)(nil); errors.As(err, &manifest) {
				FailManifest(rep, manifest)
			} else {
				rep.Fail(InPackage(t.args.Rel), "%s: %s: %s generates a jest test; %v", languageName, t.args.Rel, source.Src, err)
			}
			return nil, false
		}
		t.setup = setup
	}
	r := rule.NewRule(t.kind, source.Name)
	r.SetAttr("srcs", []string{source.Src})
	t.setup.Apply(r)
	return r, true
}

func AddNpmPackage(result language.GenerateResult, kind, name string, libraries []string) language.GenerateResult {
	pkg := rule.NewRule(kind, name)
	pkg.SetAttr("srcs", append([]string{npmManifestFile}, libraries...))
	pkg.SetAttr("visibility", []string{"//visibility:public"})
	result.Gen = append(result.Gen, pkg)
	result.Imports = append(result.Imports, WrapRefImportSet(nil))
	return result
}
