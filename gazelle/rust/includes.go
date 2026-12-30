package rust

import (
	"fmt"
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
	Path         string
	FromManifest bool
	CfgTest      bool
}

func (r IncludeRef) file(source, pkg string) (string, bool) {
	if r.FromManifest {
		return path.Join(pkg, "."+r.Path), true
	}
	return path.Join(path.Dir(source), r.Path), !path.IsAbs(r.Path)
}

const (
	compileDataAttr = "compile_data"
	includesAttr    = "dx_includes"
)

var includeMacros = map[string]bool{"include": true, "include_bytes": true, "include_str": true}

func (w *walker) macroIncludes(call syntaxNode, cfgTest bool, facts *FileFacts) {
	for _, c := range call.children() {
		if c.kind() == "token_tree" {
			w.macroFiles(macroName(call), c, cfgTest, facts)
		}
	}
}

func macroName(call syntaxNode) string {
	name := call.field("macro")
	if isScopedPath(name) {
		name = name.field("name")
	}
	if !name.valid() {
		return ""
	}
	return name.text()
}

func (w *walker) macroFiles(name string, args syntaxNode, cfgTest bool, facts *FileFacts) {
	if includeMacros[name] {
		w.include(args, cfgTest, facts)
		return
	}
	facts.KeepsManifestDir = facts.KeepsManifestDir || readsManifestDir(name, args)
	w.tokenIncludes(args, cfgTest, facts)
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
		w.macroFiles(macroNameBefore(kids, i), c, cfgTest, facts)
	}
}

func macroNameBefore(tokens []syntaxNode, i int) string {
	if i < 2 || tokens[i-1].text() != "!" {
		return ""
	}
	return tokens[i-2].text()
}

func readsManifestDir(macro string, args syntaxNode) bool {
	if macro != "env" && macro != "option_env" {
		return false
	}
	parts := macroArgs(args)
	return len(parts) > 0 && isStringLiteral(parts[0]) && stringLiteralValue(parts[0]) == common.CargoManifestDirEnv
}

func namesManifestDir(args syntaxNode) bool {
	kids := args.children()
	for i, c := range kids {
		if c.kind() == "token_tree" && (readsManifestDir(macroNameBefore(kids, i), c) || namesManifestDir(c)) {
			return true
		}
	}
	return false
}

func isStringLiteral(n syntaxNode) bool {
	return n.kind() == "string_literal" || n.kind() == "raw_string_literal"
}

func macroArgs(args syntaxNode) []syntaxNode {
	parts := slices.DeleteFunc(args.children(), syntaxNode.isComment)
	if len(parts) < 2 {
		return nil
	}
	parts = parts[1 : len(parts)-1]
	if len(parts) > 0 && parts[len(parts)-1].text() == "," {
		parts = parts[:len(parts)-1]
	}
	return parts
}

func (w *walker) include(args syntaxNode, cfgTest bool, facts *FileFacts) {
	facts.IncludesManifestDir = facts.IncludesManifestDir || namesManifestDir(args)
	parts := macroArgs(args)
	if len(parts) == 1 && isStringLiteral(parts[0]) {
		facts.Includes = append(facts.Includes, IncludeRef{Path: stringLiteralValue(parts[0]), CfgTest: cfgTest})
		return
	}
	if name, ok := manifestPath(parts); ok {
		facts.Includes = append(facts.Includes, IncludeRef{Path: name, FromManifest: true, CfgTest: cfgTest})
	}
}

func manifestPath(tokens []syntaxNode) (string, bool) {
	last := len(tokens) - 1
	if last < 2 || macroNameBefore(tokens, last) != "concat" {
		return "", false
	}
	parts := macroArgs(tokens[last])
	first := slices.IndexFunc(parts, func(n syntaxNode) bool { return n.text() == "," })
	if first < 1 || !readsManifestDir(macroNameBefore(parts, first-1), parts[first-1]) {
		return "", false
	}
	var name strings.Builder
	for i, part := range parts[first+1:] {
		switch {
		case i%2 == 1 && part.text() == ",":
		case i%2 == 0 && isStringLiteral(part):
			name.WriteString(stringLiteralValue(part))
		default:
			return "", false
		}
	}
	return name.String(), strings.HasPrefix(name.String(), "/")
}

func includedFiles(tree map[string]*FileFacts, pkg string, wanted func(testOnly bool) bool) []string {
	files := make(map[string]bool)
	for source, facts := range tree {
		for _, ref := range facts.Includes {
			file, found := ref.file(source, pkg)
			if !found || tree[file] != nil || !wanted(facts.TestOnly || ref.CfgTest) {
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
	files := common.As[[]string](r.PrivateAttr(includesAttr))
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
		files := slices.DeleteFunc(slices.Clone(includesOf(r)), func(file string) bool { return !common.OwnsFile(args, file) })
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

func lostItsCrate(args language.GenerateArgs, r *rule.Rule) bool {
	entries := common.NewEntries(args, rustKinds)
	root := effectiveCrateRoot(r)
	sources := append(r.AttrStrings("srcs"), root)
	var crates []bzl.Expr
	for _, crate := range args.File.Rules {
		if crate.Kind() != libraryKind && crate.Kind() != binaryKind || r.Kind() != testKind {
			continue
		}
		wraps := common.IsSiblingLabel(args.Config, args.Rel, r.AttrString("crate"), crate.Name())
		if wraps {
			sources = append(sources, effectiveCrateRoot(crate))
		}
		if wraps || root != "" && effectiveCrateRoot(crate) == root {
			crates = append(crates, crate.Attr(compileDataAttr))
		}
	}
	return slices.ContainsFunc(sources, func(src string) bool { return src != "" && entries.Gone(src) }) &&
		entries.CouldHaveWritten(r.Attr(compileDataAttr), crates)
}

func setManifestUse(r *rule.Rule, tree map[string]*FileFacts, testOnly bool) {
	var use manifestUse
	for _, facts := range tree {
		if facts.TestOnly && !testOnly {
			continue
		}
		use.included = use.included || facts.IncludesManifestDir
		use.kept = use.kept || facts.KeepsManifestDir
	}
	r.SetPrivateAttr(manifestUseAttr, use)
}

func noticeRefusedManifestDir(pkg string, r *rule.Rule) {
	common.NoticeSkippedFile(path.Join(pkg, "BUILD.bazel"), fmt.Sprintf(
		"cannot build %s %q: an include macro needs env!(%[3]q) to be the absolute directory, and rustc refuses to keep that directory for the other use of env!(%[3]q) in the crate; give the include macro a path relative to its source file",
		r.Kind(), r.Name(), common.CargoManifestDirEnv))
}

type manifestUse struct{ included, kept bool }

const manifestUseAttr = "dx_manifest_use"

func withoutManifestDirs(args language.GenerateArgs, gen []*rule.Rule) (restore func()) {
	absolute := common.CargoManifestDir(args.Rel)
	relative := common.CargoManifestPath(args.Rel)
	had := make(map[*rule.Rule]string)
	prior := func(r *rule.Rule) *rule.Rule {
		if args.File == nil {
			return nil
		}
		return matchingRule(args.File.Rules, r)
	}
	for _, r := range gen {
		old := prior(r)
		if old == nil || r.PrivateAttr(manifestUseAttr) == nil || keptAttr(old, rustcEnvAttr) {
			continue
		}
		text, ok := rustcEnvValue(old, common.CargoManifestDirEnv).(*bzl.StringExpr)
		if ok && (text.Value == absolute && testsCrate(r) || text.Value == relative && !testsCrate(r)) {
			had[r] = text.Value
			deleteRustcEnv(old, common.CargoManifestDirEnv)
		}
	}
	return func() {
		for _, r := range gen {
			use := common.As[manifestUse](r.PrivateAttr(manifestUseAttr))
			value := had[r]
			switch {
			case testsCrate(r) && use.kept && use.included:
				noticeRefusedManifestDir(args.Rel, r)
				continue
			case testsCrate(r) && use.included:
				value = absolute
			case testsCrate(r) && use.kept, use.included:
				continue
			case use.kept:
				value = relative
			}
			if value == "" {
				continue
			}
			target := r
			if old := prior(r); old != nil && old.Attr(rustcEnvAttr) != nil {
				target = old
			}
			_, plain := target.Attr(rustcEnvAttr).(*bzl.DictExpr)
			if target.Attr(rustcEnvAttr) != nil && !plain || keptAttr(target, rustcEnvAttr) || rustcEnvValue(target, common.CargoManifestDirEnv) != nil {
				continue
			}
			setRustcEnv(target, common.CargoManifestDirEnv, value)
		}
	}
}

func testsCrate(r *rule.Rule) bool {
	return r.Kind() == testKind || r.Kind() == benchmarkKind
}
