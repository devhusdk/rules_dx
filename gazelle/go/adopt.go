package golang

import (
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

func adoption(args language.GenerateArgs, parsed map[string]File, joins map[string][]string, rep common.Reporter) common.Adoption {
	owners := common.FileOwners(args, goKinds)
	return common.Adoption{
		Kinds:  goKinds,
		Judged: []string{"embed", "embedsrcs", "importpath", "x_defs"},
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			var out common.SourceImports
			var srcs, imports []string
			for _, file := range files {
				source, known := parsed[file.Name]
				if !known && common.HasExt(file.Name, SupportedExts) {
					var err error
					source, err = ParseFile(file.Content)
					known = err == nil && !source.Excluded
				}
				if !known {
					out.Partial = true
					continue
				}
				srcs = append(srcs, file.Name)
				imports = append(imports, source.Imports...)
			}
			if joined := joins[r.Name()]; r.Kind() == LibraryKind && len(joined) > 0 {
				for _, name := range joined {
					srcs = append(srcs, name)
					imports = append(imports, parsed[name].Imports...)
				}
				from := label.New(args.Config.RepoName, args.Rel, r.Name())
				r.SetAttr("srcs", common.KeepListed(from, args.File, "srcs", rule.ExprFromValue(joined)))
			}
			if err := setEmbedSources(args, r, parsed, srcs); err != nil {
				rep.Fail(common.InPackage(args.Rel), "go: %s: list //go:embed files: %v", args.Rel, err)
			}
			embedded, paths, whole := embeddedSources(args, owners, joins, r)
			out.Partial = out.Partial || !whole
			out.Mentioned = slices.Clone(imports)
			var inLibrary []string
			for _, name := range embedded {
				inLibrary = append(inLibrary, parsed[name].Imports...)
			}
			out.Mentioned = append(out.Mentioned, inLibrary...)
			imports = slices.DeleteFunc(imports, func(imported string) bool {
				return IsStdLib(imported) || IsCgoImport(imported) || slices.Contains(paths, imported) || slices.Contains(inLibrary, imported)
			})
			slices.Sort(imports)
			out.Imports = common.WrapImportSet(slices.Compact(imports))
			return out
		},
	}
}

func embeddedSources(args language.GenerateArgs, owners *common.Owners, joins map[string][]string, r *rule.Rule) (files, paths []string, whole bool) {
	embeds, unread := common.ReadItems(args.File, r.Attr("embed"))
	whole = r.Attr("embed") == nil || len(unread) == 0
	for _, item := range embeds {
		name, sibling := common.SiblingName(args.Config, args.Rel, item.Value)
		library := common.ExistingRule(args.File, LibraryKind, name)
		if !sibling || library == nil {
			whole = false
			continue
		}
		paths = append(paths, library.AttrString("importpath"))
		files = append(files, joins[name]...)
	}
	for _, file := range args.RegularFiles {
		if slices.ContainsFunc(owners.Embedding(file, r.Kind()), func(o common.Owner) bool { return o.Name == r.Name() }) {
			files = append(files, file)
		}
	}
	return files, paths, whole
}
