package common

import (
	"cmp"
	"errors"
	"path"
	"path/filepath"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

type JSSource struct {
	Name      string
	Src       string
	Test      bool
	NodeTest  bool
	Entry     bool
	Refs      []ImportRef
	Library   string
	Libraries []string
	Held      bool
	Tie       error
}

type JSNaming struct {
	Language    string
	LibraryKind string
	TestKind    string
	NodeTypes   string
	Exts        []string
	ModuleName  func(src string) string
	TargetName  func(src string) (string, error)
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
		name, err := n.TargetName(files[0])
		return len(files) == 1 && HasExt(files[0], n.Exts) && err == nil && name == r.Name()
	}
	return true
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
		refs := ParseSourceImportRefs(src, content, path.Join(args.Rel, path.Dir(src)))
		sources = append(sources, JSSource{
			Name:     name,
			Src:      src,
			Test:     naming.IsTest(src),
			NodeTest: importsNodeTest(refs),
			Entry:    entry,
			Refs:     naming.resolvable(refs),
		})
	}
	return sources
}

const (
	nodeRunner     = "node"
	nodeTestModule = "node:test"
)

var jestOnlyAttrs = []string{"config", "snapshots", "run_in_band", "colors", "auto_configure_reporters", "auto_configure_test_sequencer", "snapshots_ext", "quiet_snapshot_updates", "node_modules"}

func ranFile(src string) string {
	if compiled := compiledNames(src); len(compiled) > 0 {
		return compiled[len(compiled)-1]
	}
	return src
}

func importsNodeTest(refs []ImportRef) bool {
	return slices.ContainsFunc(refs, func(ref ImportRef) bool { return ref.Root == nodeTestModule })
}

func (n JSNaming) resolvable(refs []ImportRef) []ImportRef {
	out := JSImportRefs(refs)
	if n.NodeTypes != "" && importsNodeTest(refs) {
		out = append(out, ImportRef{Spec: n.NodeTypes, Root: n.NodeTypes, Optional: true})
	}
	return out
}

func (n JSNaming) isNodeTest(args language.GenerateArgs, r *rule.Rule) bool {
	srcs := ExprSources(args.File, r.Attr("srcs"))
	if r.AttrString("runner") != nodeRunner || KeptAttr(r, "runner") || HasComputedSources(r) || len(srcs) != 1 {
		return false
	}
	name, err := n.TargetName(srcs[0])
	return err == nil && name == r.Name() && r.AttrString("main") == ranFile(srcs[0])
}

func (n JSNaming) LostTest(args language.GenerateArgs, r *rule.Rule) bool {
	return n.Generates(args, r) && (r.AttrString("runner") == "" || n.isNodeTest(args, r) && !HasSourceOnDisk(args, r))
}

type JSTests struct {
	args         language.GenerateArgs
	naming       JSNaming
	customRunner map[string]bool
	jest         *JestSetup
}

func NewJSTests(args language.GenerateArgs, naming JSNaming) *JSTests {
	return &JSTests{args: args, naming: naming, customRunner: CustomRunnerTests(args.File, args.OtherGen, naming.TestKind, "jest")}
}

func (t *JSTests) HasCustomRunner(source JSSource) bool { return t.customRunner[source.Name] }

func (t *JSTests) Rule(source JSSource, rep Reporter) (*rule.Rule, bool) {
	r := rule.NewRule(t.naming.TestKind, source.Name)
	r.SetAttr("srcs", []string{source.Src})
	if source.NodeTest && t.leaveJest(source.Name) {
		r.SetAttr("main", ranFile(source.Src))
		r.SetAttr("runner", nodeRunner)
		return r, true
	}
	if t.jest == nil {
		setup, err := NewJestSetup(t.args.Config, t.args.Rel)
		if err != nil {
			if manifest := (*ManifestError)(nil); errors.As(err, &manifest) {
				FailManifest(rep, manifest)
			} else {
				rep.Fail(InPackage(t.args.Rel), "%s: %s: %s generates a jest test; %v", t.naming.Language, t.args.Rel, source.Src, err)
			}
			return nil, false
		}
		t.jest = setup
	}
	t.jest.Apply(r)
	return r, true
}

func (t *JSTests) leaveJest(name string) bool {
	existing := ExistingRule(t.args.File, t.naming.TestKind, name)
	if existing == nil {
		return true
	}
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
