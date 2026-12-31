package cc

import (
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const (
	nodeAddonExt    = ".node"
	nodeAddonPrefix = "node-addon:"
)

var napiRe = regexp.MustCompile(`\b(NAPI_MODULE|NAPI_MODULE_INIT|napi_register_module_v1)\s*\(`)

var nodeAPIHeaders = []string{"node_api.h", "node_api_types.h", "js_native_api.h", "js_native_api_types.h"}

func (l lexed) definesNodeAddon() bool { return napiRe.Match(l.code) }

type napiAddons struct {
	language.GenerateResult
	taken map[string]bool
}

func generateNapi(args language.GenerateArgs, parsed lexCache, rep common.Reporter) napiAddons {
	out := napiAddons{taken: map[string]bool{}}
	read := func(name string) []byte {
		content, err := common.ReadSource(filepath.Join(args.Dir, name))
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, path.Join(args.Rel, name), err)
		}
		return content
	}
	add := func(r *rule.Rule, sources []string) {
		var imports []string
		for _, src := range sources {
			_, found, _ := expandTextual(args, parsed, read(src))
			for _, include := range found {
				if !slices.Contains(nodeAPIHeaders, strings.TrimPrefix(include, systemInclude)) && !slices.Contains(imports, include) {
					imports = append(imports, include)
				}
			}
		}
		if common.ShouldSetVisibility(args) {
			r.SetAttr("visibility", []string{"//visibility:public"})
		}
		types := moduleName(r) + nodeAddonExt + ".d.ts"
		var declared build.Expr
		if slices.Contains(args.RegularFiles, types) {
			declared = rule.ExprFromValue([]string{types})
		}
		old := common.ExistingRule(args.File, common.NodeAddonKind, r.Name())
		common.SetOwnedAttr(r, old, "types", declared, func(written build.Expr) bool {
			list, ok := written.(*build.ListExpr)
			if !ok || len(list.List) != 1 || !isGone(args, types) {
				return false
			}
			name, ok := list.List[0].(*build.StringExpr)
			return ok && name.Value == types
		})
		out.Gen = append(out.Gen, r)
		out.Imports = append(out.Imports, common.WrapImportSet(imports))
	}
	if args.File != nil {
		for _, written := range args.File.Rules {
			if written.Kind() != common.NodeAddonKind || written.Attr("library") != nil {
				continue
			}
			sources := common.LocalSources(args.File, written, "srcs")
			var present []string
			listed := written.AttrStrings("srcs")
			local := !slices.ContainsFunc(listed, func(src string) bool {
				return strings.ContainsAny(src, ":/") || slices.Contains(args.GenFiles, src) || slices.Contains(args.RegularFiles, src)
			})
			for _, src := range sources {
				out.taken[src] = true
				if slices.Contains(args.RegularFiles, src) {
					present = append(present, src)
				}
			}
			switch {
			case len(present) > 0:
				r := rule.NewRule(common.NodeAddonKind, written.Name())
				r.SetAttr("srcs", present)
				if module := written.AttrString("module_name"); module != "" {
					r.SetAttr("module_name", module)
				}
				add(r, present)
			case local && len(listed) > 0 && !common.NewEntries(args, ccKinds).BuiltByMacro(written):
				out.Empty = append(out.Empty, rule.NewRule(common.NodeAddonKind, written.Name()))
			}
		}
	}
	owners := common.FileOwners(args, ccKinds)
	for _, name := range slices.Sorted(slices.Values(args.RegularFiles)) {
		if out.taken[name] || !IsSource(name) || IsTestSource(name) || !parsed.get(read(name)).definesNodeAddon() {
			continue
		}
		if slices.ContainsFunc(owners.Of(name), func(o common.Owner) bool { return keepsOwnAddon(args.File, o) }) {
			continue
		}
		stem := strings.TrimSuffix(name, path.Ext(name))
		r := rule.NewRule(common.NodeAddonKind, stem)
		if addonNameTaken(args, stem, name) {
			r.SetName(stem + "_node")
			r.SetAttr("module_name", stem)
		}
		r.SetAttr("srcs", []string{name})
		out.taken[name] = true
		add(r, []string{name})
	}
	return out
}

func keepsOwnAddon(f *rule.File, o common.Owner) bool {
	if !o.Ours() || o.Kind != LibraryKind {
		return o.Ours()
	}
	written := common.ExistingRule(f, LibraryKind, o.Name)
	return written != nil && written.Attr("alwayslink") != nil
}

func addonNameTaken(args language.GenerateArgs, stem, src string) bool {
	dir := path.Base(filepath.ToSlash(args.Dir))
	return slices.ContainsFunc(args.RegularFiles, func(name string) bool {
		if name == src {
			return false
		}
		ext := path.Ext(name)
		sibling := slices.Contains(common.JSModuleExts, ext)
		if sibling && strings.TrimSuffix(name, ext) == stem {
			return true
		}
		return stem == dir && (sibling || IsSource(name) || IsHeader(name))
	})
}

func moduleName(r *rule.Rule) string {
	if module := r.AttrString("module_name"); module != "" {
		return module
	}
	return r.Name()
}

func nodeAddonImports(r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if f == nil || r.Kind() != common.NodeAddonKind {
		return nil
	}
	return []resolve.ImportSpec{{Lang: languageName, Imp: nodeAddonPrefix + path.Join(f.Pkg, moduleName(r)+nodeAddonExt)}}
}

func (l *ccLang) CrossResolve(c *config.Config, ix *resolve.RuleIndex, imp resolve.ImportSpec, lang string) []resolve.FindResult {
	if imp.Lang != lang || lang != "javascript" || path.Ext(imp.Imp) != nodeAddonExt {
		return nil
	}
	return ix.FindRulesByImport(resolve.ImportSpec{Lang: languageName, Imp: nodeAddonPrefix + imp.Imp}, languageName)
}

func withoutFiles(args language.GenerateArgs, taken map[string]bool) language.GenerateArgs {
	args.RegularFiles = slices.DeleteFunc(slices.Clone(args.RegularFiles), func(name string) bool { return taken[name] })
	return args
}
