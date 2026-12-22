package rust

import (
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	bzl "github.com/bazelbuild/buildtools/build"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

type IncludeRef struct {
	Path    string
	CfgTest bool
}

const (
	compileDataAttr = "compile_data"
	includesAttr    = "dx_includes"
)

var includeMacros = map[string]bool{"include": true, "include_bytes": true, "include_str": true}

func (w *walker) macroIncludes(call syntaxNode, cfgTest bool, facts *FileFacts) {
	name := call.field("macro")
	if isScopedPath(name) {
		name = name.field("name")
	}
	if !name.valid() {
		return
	}
	for _, c := range call.children() {
		if c.kind() != "token_tree" {
			continue
		}
		if includeMacros[name.text()] {
			w.include(c, cfgTest, facts)
		}
		w.tokenIncludes(c, cfgTest, facts)
	}
}

func (w *walker) attributeIncludes(attr syntaxNode, cfgTest bool, facts *FileFacts) {
	if !attr.valid() {
		return
	}
	for _, c := range attr.children() {
		switch c.kind() {
		case "macro_invocation":
			w.macroIncludes(c, cfgTest, facts)
		case "token_tree":
			w.tokenIncludes(c, cfgTest, facts)
		}
	}
}

func (w *walker) tokenIncludes(tt syntaxNode, cfgTest bool, facts *FileFacts) {
	kids := tt.children()
	for i, c := range kids {
		if c.kind() != "token_tree" {
			continue
		}
		if i >= 2 && kids[i-1].text() == "!" && includeMacros[kids[i-2].text()] {
			w.include(c, cfgTest, facts)
		}
		w.tokenIncludes(c, cfgTest, facts)
	}
}

func (w *walker) include(args syntaxNode, cfgTest bool, facts *FileFacts) {
	var parts []syntaxNode
	for _, c := range args.children() {
		if !c.isComment() {
			parts = append(parts, c)
		}
	}
	if len(parts) == 4 && parts[2].text() == "," {
		parts = slices.Delete(parts, 2, 3)
	}
	if len(parts) != 3 || parts[1].kind() != "string_literal" && parts[1].kind() != "raw_string_literal" {
		return
	}
	facts.Includes = append(facts.Includes, IncludeRef{Path: stringLiteralValue(parts[1]), CfgTest: cfgTest})
}

func includedFiles(tree map[string]*FileFacts, pkg string, wanted func(testOnly bool) bool) []string {
	files := make(map[string]bool)
	for source, facts := range tree {
		for _, ref := range facts.Includes {
			file := path.Join(path.Dir(source), ref.Path)
			if path.IsAbs(ref.Path) || tree[file] != nil || !wanted(facts.TestOnly || ref.CfgTest) {
				continue
			}
			if pkg != "" {
				var inside bool
				if file, inside = strings.CutPrefix(file, pkg+"/"); !inside {
					continue
				}
			}
			files[file] = true
		}
	}
	return slices.Sorted(maps.Keys(files))
}

func includesOf(r *rule.Rule) []string {
	files, _ := r.PrivateAttr(includesAttr).([]string)
	return files
}

func setIncludes(args language.GenerateArgs, gen []*rule.Rule) error {
	entries := common.NewEntries(args, rustKinds)
	missing := func(_ string, kind common.EntryKind) bool { return kind == common.MissingEntry }
	selfContained := func(r *rule.Rule) bool { return unitTestOf(r) != "" && r.AttrString("crate_root") != "" }
	set := func(r *rule.Rule) error {
		target := r
		if args.File != nil {
			if prior := matchingRule(args.File.Rules, r); prior != nil && prior.Attr(compileDataAttr) != nil {
				target = prior
			}
		}
		if keptAttr(target, compileDataAttr) {
			return nil
		}
		old := target.Attr(compileDataAttr)
		var inherited bzl.Expr
		if selfContained(r) {
			inherited = crateCompileData(args.File, unitTestOf(r))
		}
		files := slices.DeleteFunc(slices.Clone(includesOf(r)), func(file string) bool { return !ownsFile(args, file) })
		merged, ok := entries.Inherit(old, inherited, files, missing)
		switch {
		case !ok:
			return unequalCrateAttr(args.File, r.Name(), unitTestOf(r), compileDataAttr, old, inherited)
		case merged == nil:
			target.DelAttr(compileDataAttr)
		case old == nil || bzl.FormatString(merged) != bzl.FormatString(old):
			target.SetAttr(compileDataAttr, merged)
		}
		return nil
	}
	for _, inherits := range []bool{false, true} {
		for _, r := range gen {
			if selfContained(r) != inherits {
				continue
			}
			if err := set(r); err != nil {
				return err
			}
		}
	}
	return nil
}

func crateCompileData(file *rule.File, name string) bzl.Expr {
	for _, kind := range []string{libraryKind, binaryKind} {
		if crate := common.ExistingRule(file, kind, name); crate != nil {
			return crate.Attr(compileDataAttr)
		}
	}
	return nil
}

func couldHaveIncluded(args language.GenerateArgs, r *rule.Rule, gen []*rule.Rule) bool {
	entries := common.NewEntries(args, rustKinds)
	root := effectiveCrateRoot(r)
	var crates []bzl.Expr
	lost := root != "" && entries.Gone(root)
	for _, crate := range args.File.Rules {
		if crate.Kind() != libraryKind && crate.Kind() != binaryKind || r.Kind() != testKind {
			continue
		}
		if r.AttrString("crate") == ":"+crate.Name() || root != "" && effectiveCrateRoot(crate) == root {
			lost = lost || r.Name() == common.UnitTestName(crate.Name())
			crates = append(crates, crate.Attr(compileDataAttr))
		}
	}
	return entries.CouldHaveWritten(r.Attr(compileDataAttr), crates, func(file string) bool {
		return lost || slices.ContainsFunc(gen, func(from *rule.Rule) bool {
			return from.Kind() == r.Kind() && root != "" && effectiveCrateRoot(from) == root && slices.Contains(includesOf(from), file)
		})
	})
}

func ownsFile(args language.GenerateArgs, file string) bool {
	if !common.IsFile(args.Config, path.Join(args.Rel, file)) {
		return false
	}
	for dir := path.Dir(file); dir != "."; dir = path.Dir(dir) {
		if dir == ".." || common.HasBuildFile(args.Config, path.Join(args.Rel, dir)) {
			return false
		}
	}
	return true
}
