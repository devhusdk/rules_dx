package common

import (
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type BinarySpec struct {
	AltKinds []string
	Make     func(r, old *rule.Rule, src string, content []byte, parsed ParsedSource) error
}

type mainSource struct {
	src     string
	content []byte
	parsed  ParsedSource
}

func (spec SingleDirSpec) binaryKind(kind string) bool {
	return spec.Binaries != nil && (kind == spec.MainRule || slices.Contains(spec.Binaries.AltKinds, kind))
}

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

type generatedBinary struct {
	rule   *rule.Rule
	edited bool
}

func (b generatedBinary) optionalImports(lib label.Label) bool {
	return b.rule != nil && (b.edited || !dependsOnlyOn(b.rule, lib))
}

type generatedBinaries map[string]generatedBinary

func (spec SingleDirSpec) generatedBinaries(args language.GenerateArgs, kinds map[string]rule.KindInfo, libName string) generatedBinaries {
	found := make(generatedBinaries)
	if args.File == nil || spec.Binaries == nil {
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
		edited := entries.editedBinary(r, libName)
		if err == nil && spec.parseSource(content, spec.isMainFile(src)).Main ||
			err == nil && !edited && dependsOnlyOn(r, ruleLabel(args, libName)) ||
			os.IsNotExist(err) && !edited {
			found[src] = generatedBinary{rule: r, edited: edited}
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
		if existing.rule.Name() == name {
			return true
		}
	}
	return false
}

func (spec SingleDirSpec) binaryName(args language.GenerateArgs, libName, src string, mains []mainSource, generated generatedBinaries) (string, error) {
	reused := make(map[string]bool)
	for old, existing := range generated {
		if !slices.ContainsFunc(mains, func(m mainSource) bool { return m.src == old }) {
			reused[existing.rule.Name()] = true
		}
	}
	rules := slices.Clone(args.OtherGen)
	if args.File != nil {
		rules = append(rules, args.File.Rules...)
	}
	stem := stemOf(src)
	claimants := []string{path.Join(args.Rel, src)}
	for _, name := range []string{stem, BinaryName(stem)} {
		at := slices.IndexFunc(rules, func(r *rule.Rule) bool { return r.Name() == name && !reused[name] })
		if name != libName && at < 0 {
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
	old := existing.rule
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
		if err := spec.Binaries.Make(r, old, main.src, main.content, main.parsed); err != nil {
			return nil, err
		}
	}
	if !lib.empty && !existing.edited {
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

func (spec SingleDirSpec) ownsBinaries(generated generatedBinaries, owns func(*rule.Rule) bool) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		if spec.binaryKind(r.Kind()) {
			return generated.named(r.Name())
		}
		return owns == nil || owns(r)
	}
}
