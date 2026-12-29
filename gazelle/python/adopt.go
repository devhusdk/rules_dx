package python

import (
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var pytestRefs = []common.ImportRef{
	{Spec: pytestImport, Root: pytestImport},
	{Spec: coverageImport, Root: coverageImport, Optional: true, Implied: true},
}

var benchRefs = append(slices.Clone(pytestRefs), common.ImportRef{Spec: benchImport, Root: benchImport, Implied: true})

func adoption(args language.GenerateArgs, pkgDotted string) common.Adoption {
	owners := common.FileOwners(args, pythonKinds)
	kinds := maps.Clone(pythonKinds)
	delete(kinds, ruffKind)
	return common.Adoption{
		Kinds:  kinds,
		Judged: []string{"aspect_hints", "imports"},
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			if takesDepGroup(r) && r.Kind() != libraryKind {
				needDepGroup(args, r)
			}
			var out common.SourceImports
			var refs []common.ImportRef
			var names, described []string
			inLibrary := common.InSiblingLibrary(args, owners, r, "deps", libraryKind)
			for _, file := range files {
				if !common.HasExt(file.Name, SupportedExts) {
					out.Partial = true
					continue
				}
				names = append(names, file.Name)
				described = append(described, strings.TrimSuffix(file.Name, "i"))
				module, pkg := ParseModule(file.Content), packageOf(file.Name, pkgDotted)
				found, err := importRefs(module.Imports, pkg)
				mentioned, mentionErr := importRefs(module.Mentioned, pkg)
				out.Partial = out.Partial || mentionErr != nil
				out.Partial = out.Partial || module.Broken
				if err != nil {
					out.Partial = true
					continue
				}
				for _, ref := range slices.Concat(found, mentioned) {
					out.Mentioned = append(out.Mentioned, ref.Spec)
				}
				if r.Kind() != libraryKind {
					settings, settingsErr := djangoRefs(args.Config, args.Rel, module.DjangoSettings)
					out.Partial = out.Partial || settingsErr != nil
					refs = append(refs, settings...)
				}
				if strings.HasSuffix(file.Name, ".py") && !inLibrary(file.Name) {
					refs = append(refs, found...)
				}
			}
			out.Mentioned = append(out.Mentioned, localModules(described, pkgDotted)...)
			refs = dropLocalRefs(refs, names, pkgDotted)
			if isDjangoTest(args.File, r) {
				modules, modulesErr := djangoTestModules(args, pkgDotted)
				discovered, refsErr := importRefs(modules, "")
				out.Partial = out.Partial || modulesErr != nil || refsErr != nil
				refs = append(refs, discovered...)
			}
			if runner := r.AttrString("runner"); r.Kind() == testKind && (r.Attr("runner") == nil || runner == "pytest") {
				refs = append(refs, pytestRefs...)
			}
			if r.Kind() == benchKind {
				refs = append(refs, benchRefs...)
			}
			out.Imports = common.WrapRefImportSet(mergeRefs(refs))
			return out
		},
	}
}

func moduleName(file, pkgDotted string) string {
	return packageOf(file, pkgDotted) + "." + strings.TrimSuffix(path.Base(file), ".py")
}

func packageOf(file, pkgDotted string) string {
	dir := path.Dir(file)
	if dir == "." {
		return pkgDotted
	}
	return strings.TrimPrefix(pkgDotted+"."+strings.ReplaceAll(dir, "/", "."), ".")
}
