package common

import (
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

type BinarySpec struct {
	AltKinds  []string
	MainClass bool
	FileClass func(stem string) string
	Generated func(attr string, value build.Expr) bool
	Make      func(r *rule.Rule, existing ExistingBinary, src string, content []byte, parsed ParsedSource) error
	Split     func(main string, sources map[string]ParsedSource) error
	SplitTest func(main string, source ParsedSource, test string, parsed ParsedSource) error
	FoldNames bool
}

type ExistingBinary struct {
	Rule   *rule.Rule
	Edited bool
}

type mainSource struct {
	src     string
	content []byte
	parsed  ParsedSource
}

func (spec SingleDirSpec) binaryKind(kind string) bool {
	return spec.Binaries != nil && (kind == spec.MainRule || slices.Contains(spec.Binaries.AltKinds, kind))
}

var jvmBinaryKinds = []string{"java_binary", "kotlin_binary", "scala_binary"}

func stemOf(src string) string { return strings.TrimSuffix(src, path.Ext(src)) }

func BinarySource(file *rule.File, r *rule.Rule) (string, bool) {
	srcs := r.AttrStrings("srcs")
	if len(srcs) != 1 || !isLocalTestSrc(srcs[0]) || len(ruleSources(file, r)) != 1 {
		return "", false
	}
	stem := stemOf(srcs[0])
	return srcs[0], r.Name() == stem || r.Name() == BinaryName(stem)
}

func ruleLabel(args language.GenerateArgs, name string) label.Label {
	return label.New(args.Config.RepoName, args.Rel, name)
}

func (b ExistingBinary) optionalImports(lib label.Label) bool {
	return b.Rule != nil && (b.Edited || !dependsOnlyOn(b.Rule, lib))
}

type generatedBinaries map[string]ExistingBinary

func (spec SingleDirSpec) generatedBinaries(args language.GenerateArgs, kinds map[string]rule.KindInfo, libName string) generatedBinaries {
	found := make(generatedBinaries)
	if args.File == nil || spec.Binaries == nil || spec.Binaries.MainClass {
		return found
	}
	owners := make(map[string]int)
	entries := NewEntries(args, kinds)
	for _, r := range args.File.Rules {
		if !spec.binaryKind(r.Kind()) {
			continue
		}
		for _, src := range LocalSources(args.File, r, "srcs") {
			owners[src]++
		}
		src, shaped := BinarySource(args.File, r)
		if !shaped || r.ShouldKeep() || !spec.IsSource(src) {
			continue
		}
		content, err := ReadSource(filepath.Join(args.Dir, src))
		edited := entries.editedBinary(r, libName, spec.Binaries.Generated)
		if err == nil && spec.parseSource(content, spec.isMainFile(src)).Main ||
			os.IsNotExist(err) && !edited {
			found[src] = ExistingBinary{Rule: r, Edited: edited}
		}
	}
	for src, count := range owners {
		if count > 1 {
			delete(found, src)
		}
	}
	return found
}

func dependsOnlyOn(r *rule.Rule, lib label.Label) bool {
	deps := r.Attr("deps")
	if deps == nil {
		return true
	}
	_, selects, ok := splitSelects(deps)
	return ok && len(selects) == 0 && !slices.ContainsFunc(ListedStrings(deps), func(dep string) bool { return CanonicalLabel(lib, dep) != lib })
}

func (b generatedBinaries) named(name string) bool {
	for _, existing := range b {
		if existing.Rule.Name() == name {
			return true
		}
	}
	return false
}

func (spec SingleDirSpec) checkSplit(mains []mainSource, library map[string]ParsedSource, generated generatedBinaries) []error {
	if spec.Binaries == nil || spec.Binaries.Split == nil {
		return nil
	}
	sources := maps.Clone(library)
	for _, main := range mains {
		sources[main.src] = main.parsed
	}
	var errs []error
	for _, main := range mains {
		if generated[main.src].Rule != nil {
			continue
		}
		if err := spec.Binaries.Split(main.src, sources); err != nil {
			errs = append(errs, err)
		}
	}
	return errs
}

func (spec SingleDirSpec) checkTestSplit(args language.GenerateArgs, mains []mainSource, generated generatedBinaries, name, src string, parsed ParsedSource) []error {
	if spec.Binaries == nil || spec.Binaries.SplitTest == nil {
		return nil
	}
	tested := ExistingRule(args.File, spec.Tests.Kind, name) != nil
	var errs []error
	for _, main := range mains {
		if tested && generated[main.src].Rule != nil {
			continue
		}
		if err := spec.Binaries.SplitTest(main.src, main.parsed, src, parsed); err != nil {
			errs = append(errs, err)
		}
	}
	return errs
}

func (spec SingleDirSpec) namesLibrary(name, libName string) bool {
	return name == libName || spec.Binaries.FoldNames && strings.EqualFold(name, libName)
}

func (spec SingleDirSpec) binaryName(args language.GenerateArgs, libName, src string, mains []mainSource, generated generatedBinaries) (string, error) {
	reused := make(map[string]bool)
	for old, existing := range generated {
		if !slices.ContainsFunc(mains, func(m mainSource) bool { return m.src == old }) {
			reused[existing.Rule.Name()] = true
		}
	}
	rules := slices.Clone(args.OtherGen)
	if args.File != nil {
		rules = append(rules, args.File.Rules...)
	}
	stem := stemOf(src)
	claimants := []string{path.Join(args.Rel, src)}
	for _, name := range []string{stem, BinaryName(stem)} {
		if name == "" {
			continue
		}
		at := slices.IndexFunc(rules, func(r *rule.Rule) bool { return r.Name() == name && !reused[name] })
		if !spec.namesLibrary(name, libName) && at < 0 {
			return name, nil
		}
		if at >= 0 {
			claimants = append(claimants, "handwritten:"+rules[at].Kind()+":"+name)
		}
	}
	return "", &CollisionError{Name: BinaryName(stem), Claimants: claimants}
}

func (spec SingleDirSpec) makeBinary(args language.GenerateArgs, lib dirLibrary, main mainSource, generated generatedBinaries) (*rule.Rule, error) {
	existing := generated[main.src]
	old := existing.Rule
	kind := spec.MainRule
	var name string
	var deps []string
	if old != nil {
		kind, name, deps = old.Kind(), old.Name(), ListedStrings(old.Attr("deps"))
	} else {
		var err error
		if name, err = spec.binaryName(args, lib.name, main.src, lib.mains, generated); err != nil {
			return nil, err
		}
	}
	r := rule.NewRule(kind, name)
	r.SetAttr("srcs", []string{main.src})
	if spec.Binaries.Make != nil {
		if err := spec.Binaries.Make(r, existing, main.src, main.content, main.parsed); err != nil {
			return nil, err
		}
	}
	if !lib.empty && !existing.Edited {
		deps = append(deps, ":"+lib.name)
	}
	if len(deps) > 0 {
		r.SetAttr("deps", UnionLabels(ruleLabel(args, name), deps))
	}
	return r, nil
}

func dropRemovedDeps(args language.GenerateArgs, r *rule.Rule, empty []*rule.Rule) {
	var left []string
	for _, dep := range r.AttrStrings("deps") {
		target := CanonicalLabel(ruleLabel(args, r.Name()), dep)
		if !slices.ContainsFunc(empty, func(gone *rule.Rule) bool {
			existing := ExistingRule(args.File, gone.Kind(), gone.Name())
			return target == ruleLabel(args, gone.Name()) && existing != nil && !existing.ShouldKeep()
		}) {
			left = append(left, dep)
		}
	}
	if len(left) == 0 {
		r.DelAttr("deps")
		return
	}
	r.SetAttr("deps", left)
}

func className(class string) string { return class[strings.LastIndex(class, ".")+1:] }

func outerClass(class string) string {
	outer, _, _ := strings.Cut(className(class), "$")
	return outer
}

func JoinDot(a, b string) string {
	if a == "" {
		return b
	}
	return a + "." + b
}

func (spec SingleDirSpec) fileClass(src string) string {
	stem := stemOf(src)
	if spec.Binaries.FileClass == nil {
		return stem
	}
	return spec.Binaries.FileClass(stem)
}

func (spec SingleDirSpec) mainClass(main mainSource) string {
	if main.parsed.MainClass != "" {
		return main.parsed.MainClass
	}
	return JoinDot(main.parsed.Package, spec.fileClass(main.src))
}

func (spec SingleDirSpec) namedAfter(class, src string) bool {
	outer := outerClass(class)
	return outer == stemOf(src) || outer == spec.fileClass(src)
}

func (spec SingleDirSpec) replacedBy(lib dirLibrary, main mainSource, written, class string) bool {
	name := className(written)
	return name == className(class) ||
		written == JoinDot(main.parsed.Package, name) && !lib.launchable[name] &&
			(outerClass(written) == outerClass(class) || spec.namedAfter(written, main.src))
}

func (spec SingleDirSpec) generatedClassBinary(entries *Entries, r *rule.Rule, src string) (library string, ok bool) {
	stem := stemOf(src)
	deps, literal := r.Attr("runtime_deps").(*build.ListExpr)
	if r.Kind() != spec.MainRule || r.ShouldKeep() || r.AttrString("main_class") == "" ||
		r.Name() != stem && r.Name() != BinaryName(stem) ||
		!literal || len(deps.List) != 1 || entries.editedBinary(r, "", nil) {
		return "", false
	}
	dep, literal := deps.List[0].(*build.StringExpr)
	if !literal || rule.ShouldKeep(dep) {
		return "", false
	}
	return entries.localName(dep.Value)
}

func (spec SingleDirSpec) makeClassBinary(args language.GenerateArgs, entries *Entries, lib dirLibrary, main mainSource) (*rule.Rule, error) {
	stem := stemOf(main.src)
	class := spec.mainClass(main)
	var name string
	handwritten := false
	if args.File != nil {
		for _, r := range args.File.Rules {
			if !slices.Contains(jvmBinaryKinds, r.Kind()) {
				continue
			}
			written := r.AttrString("main_class")
			sameFile := r.Kind() == spec.MainRule || written == ""
			library, generated := spec.generatedClassBinary(entries, r, main.src)
			switch {
			case generated && library == lib.name && spec.replacedBy(lib, main, written, class):
				name = r.Name()
			case written == class, sameFile && r.Attr("srcs") == nil && (r.Name() == stem || r.Name() == BinaryName(stem)):
				handwritten = true
			}
		}
	}
	if name == "" {
		if handwritten {
			return nil, nil
		}
		var err error
		if name, err = spec.binaryName(args, lib.name, main.src, nil, nil); err != nil {
			return nil, err
		}
	}
	r := rule.NewRule(spec.MainRule, name)
	r.SetAttr("main_class", class)
	r.SetAttr("runtime_deps", []string{":" + lib.name})
	return r, nil
}

func (spec SingleDirSpec) staleClassBinary(args language.GenerateArgs, entries *Entries, current dirLibrary, r *rule.Rule) bool {
	class := r.AttrString("main_class")
	if slices.ContainsFunc(current.mains, func(main mainSource) bool { return spec.mainClass(main) == class }) {
		return false
	}
	return slices.ContainsFunc(args.File.Rules, func(lib *rule.Rule) bool {
		return lib.Kind() == spec.LibraryKind && slices.ContainsFunc(LocalSources(args.File, lib, "srcs"), func(src string) bool {
			library, generated := spec.generatedClassBinary(entries, r, src)
			return generated && library == lib.Name() && spec.namedAfter(class, src) && entries.Gone(src)
		})
	})
}

func (spec SingleDirSpec) ownsBinaries(args language.GenerateArgs, kinds map[string]rule.KindInfo, lib dirLibrary, generated generatedBinaries, owns func(*rule.Rule) bool) func(*rule.Rule) bool {
	entries := NewEntries(args, kinds)
	return func(r *rule.Rule) bool {
		if spec.binaryKind(r.Kind()) {
			if spec.Binaries.MainClass {
				return spec.staleClassBinary(args, entries, lib, r)
			}
			return generated.named(r.Name())
		}
		return owns == nil || owns(r)
	}
}
