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

func setIncludes(args language.GenerateArgs, gen []*rule.Rule) {
	entries := common.NewEntries(args, rustKinds)
	for _, r := range gen {
		files := slices.DeleteFunc(slices.Clone(includesOf(r)), func(file string) bool { return !ownsFile(args, file) })
		if len(files) == 0 {
			continue
		}
		target := r
		if args.File != nil {
			if prior := matchingRule(args.File.Rules, r); prior != nil && prior.Attr(compileDataAttr) != nil {
				target = prior
			}
		}
		if common.KeptAttr(target, compileDataAttr) {
			continue
		}
		old := target.Attr(compileDataAttr)
		merged := entries.Merge(old, files, func(_ string, kind common.EntryKind) bool { return kind == common.MissingEntry })
		if old == nil || bzl.FormatString(merged) != bzl.FormatString(old) {
			target.SetAttr(compileDataAttr, merged)
		}
	}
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
