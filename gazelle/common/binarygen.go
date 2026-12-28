package common

import (
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

type BinarySpec struct {
	AltKinds          []string
	MainAttr          bool
	Clashes           func(name, libName string) bool
	MainClass         bool
	DepsFollowImports bool
	LibraryByImport   bool
	Shared            func(src string, parsed ParsedSource) bool
	FileClass         func(stem string) string
	Generated         func(attr string, value build.Expr) bool
	Imports           func(src string, parsed ParsedSource) []string
	Drops             func(binary, src string) bool
	Derived           func(c *config.Config, dep label.Label) bool
	Make              func(r *rule.Rule, existing ExistingBinary, src string, content []byte, parsed ParsedSource) error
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

func BinarySource(file *rule.File, r *rule.Rule) (string, bool) { return binarySource(file, r, nil) }

func binarySource(file *rule.File, r *rule.Rule, globals map[string]ParsedSource) (string, bool) {
	srcs := withoutGlobals(r.AttrStrings("srcs"), globals)
	if len(srcs) != 1 || slices.ContainsFunc(withoutGlobals(ruleSources(file, r), globals), func(src string) bool { return src != srcs[0] }) {
		return "", false
	}
	return namedSource(r, srcs[0])
}

func namedSource(r *rule.Rule, src string) (string, bool) {
	stem := stemOf(src)
	return src, isLocalTestSrc(src) && (r.Name() == stem || r.Name() == BinaryName(stem))
}

func (b BinarySpec) sourceAttr() string {
	if b.MainAttr {
		return "main"
	}
	return "srcs"
}

func (b BinarySpec) source(file *rule.File, r *rule.Rule, globals map[string]ParsedSource) (string, bool) {
	if b.MainAttr {
		return namedSource(r, r.AttrString("main"))
	}
	return binarySource(file, r, globals)
}

func (b BinarySpec) staysInLibrary(src string, parsed ParsedSource) bool {
	return b.MainClass || b.Shared != nil && b.Shared(src, parsed)
}

func (b BinarySpec) imports(src string, parsed ParsedSource) []string {
	if b.Imports == nil {
		return parsed.Imports
	}
	return b.Imports(src, parsed)
}

func (b *BinarySpec) drops(binary, src string) bool {
	return b != nil && b.Drops != nil && b.Drops(binary, src)
}

func (b *BinarySpec) writtenDeps(args language.GenerateArgs, old *rule.Rule) []string {
	deps := ListedStrings(old.Attr("deps"))
	if b.Derived == nil {
		return deps
	}
	return slices.DeleteFunc(deps, func(dep string) bool {
		return b.Derived(args.Config, CanonicalLabel(ruleLabel(args, old.Name()), dep))
	})
}

func ImportedInDir(args language.GenerateArgs, languageName string, isSource func(file string) bool, parse func(content []byte) []string, rep Reporter) func(name string) bool {
	imports := sync.OnceValue(func() []string {
		files := slices.DeleteFunc(slices.Clone(args.RegularFiles), func(file string) bool { return !isSource(file) })
		return ReadImports(args, languageName, files, parse, rep)
	})
	return func(name string) bool { return slices.Contains(imports(), name) }
}

func ruleLabel(args language.GenerateArgs, name string) label.Label {
	return label.New(args.Config.RepoName, args.Rel, name)
}

func isTarget(dep string, target label.Label) bool {
	return CanonicalLabel(target, dep) == label.New("", target.Pkg, target.Name)
}

func (b ExistingBinary) optionalImports() bool {
	return b.Rule != nil && (b.Edited || !listsDeps(b.Rule))
}

type generatedBinaries map[string]ExistingBinary

func (spec SingleDirSpec) generatedBinaries(args language.GenerateArgs, kinds map[string]rule.KindInfo) generatedBinaries {
	found := make(generatedBinaries)
	if args.File == nil || spec.Binaries == nil || spec.Binaries.MainClass {
		return found
	}
	owners := FileOwners(args, kinds)
	entries := NewEntries(args, kinds)
	for _, r := range args.File.Rules {
		if !spec.binaryKind(r.Kind()) {
			continue
		}
		src, shaped := spec.Binaries.source(args.File, r, spec.Globals)
		if !shaped || r.ShouldKeep() || !spec.IsSource(src) {
			continue
		}
		content, err := ReadSource(filepath.Join(args.Dir, src))
		edited := entries.editedAttrs(r, spec.Binaries.Generated)
		if err == nil && spec.parseFile(src, content).Main ||
			os.IsNotExist(err) && !edited {
			found[src] = ExistingBinary{Rule: r, Edited: edited}
		}
	}
	maps.DeleteFunc(found, func(src string, existing ExistingBinary) bool {
		return slices.ContainsFunc(owners.Of(src), func(o Owner) bool {
			return o.Ours() && spec.binaryKind(o.Kind) && o.Attr == spec.Binaries.sourceAttr() && o.Name != existing.Rule.Name()
		})
	})
	return found
}

func listsDeps(r *rule.Rule) bool {
	deps := r.Attr("deps")
	if deps == nil {
		return true
	}
	_, selects, ok := splitSelects(deps)
	return ok && len(selects) == 0
}

func (b generatedBinaries) named(name string) bool {
	for _, existing := range b {
		if existing.Rule.Name() == name {
			return true
		}
	}
	return false
}

func (spec SingleDirSpec) namesLibrary(name, libName string) bool {
	return name == libName || spec.Binaries.Clashes != nil && spec.Binaries.Clashes(name, libName)
}

func (spec SingleDirSpec) binaryName(args language.GenerateArgs, lib dirLibrary, src string, mains []mainSource, generated generatedBinaries, named []*rule.Rule) (string, *rule.Rule) {
	reused := make(map[string]bool)
	for old, existing := range generated {
		if !slices.ContainsFunc(mains, func(m mainSource) bool { return m.src == old }) {
			reused[existing.Rule.Name()] = true
		}
	}
	rules := slices.Concat(args.OtherGen, named)
	if args.File != nil {
		rules = append(rules, args.File.Rules...)
	}
	stem := stemOf(src)
	var holder *rule.Rule
	for _, name := range []string{stem, BinaryName(stem)} {
		if name == "" {
			continue
		}
		at := slices.IndexFunc(rules, func(r *rule.Rule) bool { return r.Name() == name && !reused[name] })
		switch {
		case lib.rule != nil && spec.namesLibrary(name, lib.name):
			holder = lib.rule
		case at >= 0:
			holder = rules[at]
		case spec.namesLibrary(name, lib.name):
			holder = nil
		default:
			return name, nil
		}
	}
	return BinaryName(stem), holder
}

func (spec SingleDirSpec) makeBinary(args, left language.GenerateArgs, lib dirLibrary, main mainSource, generated generatedBinaries, named []*rule.Rule) (*rule.Rule, *rule.Rule, error) {
	existing := generated[main.src]
	old := existing.Rule
	kind := spec.MainRule
	var name string
	var deps []string
	if old != nil {
		kind, name, deps = old.Kind(), old.Name(), spec.Binaries.writtenDeps(args, old)
		if spec.Binaries.DepsFollowImports && !existing.optionalImports() {
			library := ruleLabel(args, lib.name)
			deps = slices.DeleteFunc(deps, func(dep string) bool { return !isTarget(dep, library) })
		}
	} else {
		var holder *rule.Rule
		if name, holder = spec.binaryName(left, lib, main.src, lib.mains, generated, named); holder != nil {
			return rule.NewRule(kind, name), holder, nil
		}
	}
	r := rule.NewRule(kind, name)
	if spec.Binaries.MainAttr {
		r.SetAttr("main", main.src)
	} else {
		r.SetAttr("srcs", UnionStrings([]string{main.src}, lib.globals))
	}
	if spec.Binaries.Make != nil {
		if err := spec.Binaries.Make(r, existing, main.src, main.content, main.parsed); err != nil {
			return nil, nil, err
		}
	}
	if !lib.empty && !existing.Edited && !spec.Binaries.LibraryByImport {
		deps = append(deps, ":"+lib.name)
	}
	if len(deps) > 0 {
		r.SetAttr("deps", UnionLabels(ruleLabel(args, name), deps))
	}
	return r, nil, nil
}

func dropRemovedDeps(args language.GenerateArgs, r *rule.Rule, empty []*rule.Rule) {
	var left []string
	for _, dep := range r.AttrStrings("deps") {
		if !slices.ContainsFunc(empty, func(gone *rule.Rule) bool {
			existing := ExistingRule(args.File, gone.Kind(), gone.Name())
			return isTarget(dep, ruleLabel(args, gone.Name())) && existing != nil && !existing.ShouldKeep()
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

const friendsAttr = "internals_visible_to"

const commonSourcesAttr = "common_srcs"

func assemblyName(file *rule.File, kind, name string) string {
	if existing := ExistingRule(file, kind, name); existing != nil {
		if out := existing.AttrString("out"); out != "" {
			return out
		}
	}
	return name
}

func setFriends(args language.GenerateArgs, lib *rule.Rule, dependents, empty []*rule.Rule) {
	var friends []string
	if existing := ExistingRule(args.File, lib.Kind(), lib.Name()); existing != nil {
		_, _, listed := splitSelects(existing.Attr(friendsAttr))
		if existing.Attr("keyfile") != nil || existing.Attr(friendsAttr) != nil && !listed {
			CarryAttr(args.File, lib, friendsAttr)
			return
		}
		friends = ListedStrings(existing.Attr(friendsAttr))
	}
	for _, gone := range empty {
		existing := ExistingRule(args.File, gone.Kind(), gone.Name())
		if existing == nil || existing.ShouldKeep() {
			continue
		}
		name := assemblyName(args.File, gone.Kind(), gone.Name())
		friends = slices.DeleteFunc(friends, func(friend string) bool { return friend == name })
	}
	library := ruleLabel(args, lib.Name())
	for _, r := range dependents {
		name := assemblyName(args.File, r.Kind(), r.Name())
		uses := slices.ContainsFunc(r.AttrStrings("deps"), func(dep string) bool { return isTarget(dep, library) })
		if uses && !slices.Contains(friends, name) {
			friends = append(friends, name)
		}
	}
	if len(friends) > 0 {
		lib.SetAttr(friendsAttr, friends)
	}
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
	stem := stemOf(path.Base(src))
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
	return outer == stemOf(path.Base(src)) || outer == spec.fileClass(src)
}

func (spec SingleDirSpec) replacedBy(lib dirLibrary, main mainSource, written, class string) bool {
	name := className(written)
	return name == className(class) ||
		written == JoinDot(main.parsed.Package, name) && !lib.launchable[name] &&
			(outerClass(written) == outerClass(class) || spec.namedAfter(written, main.src))
}

func (spec SingleDirSpec) generatedClassBinary(entries *Entries, r *rule.Rule, src string) (library string, ok bool) {
	stem := stemOf(src)
	deps, literal := withoutRuntimeLabels(entries.args.Config, entries.args.Rel, r.Attr(runtimeDepsAttr)).(*build.ListExpr)
	if r.Kind() != spec.MainRule || r.ShouldKeep() || r.AttrString("main_class") == "" ||
		r.Name() != stem && r.Name() != BinaryName(stem) ||
		!literal || len(deps.List) != 1 || entries.editedBinary(r, "") {
		return "", false
	}
	dep, literal := deps.List[0].(*build.StringExpr)
	if !literal || rule.ShouldKeep(dep) {
		return "", false
	}
	return entries.localName(dep.Value)
}

func (spec SingleDirSpec) makeClassBinary(args, left language.GenerateArgs, entries *Entries, lib dirLibrary, main mainSource, named []*rule.Rule) (*rule.Rule, *rule.Rule) {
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
	var holder *rule.Rule
	if name == "" {
		if handwritten {
			return nil, nil
		}
		name, holder = spec.binaryName(left, lib, main.src, nil, nil, named)
	}
	r := rule.NewRule(spec.MainRule, name)
	r.SetAttr("main_class", class)
	r.SetAttr("runtime_deps", []string{":" + lib.name})
	return r, holder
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
		return owns(r)
	}
}
