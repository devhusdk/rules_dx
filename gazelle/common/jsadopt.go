package common

import (
	"path"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func InSiblingLibrary(args language.GenerateArgs, owners *Owners, r *rule.Rule, attr, libraryKind string) func(file string) bool {
	var siblings []string
	for _, dep := range ExprSources(args.File, r.Attr(attr)) {
		if name, sibling := SiblingName(args.Config, args.Rel, dep); sibling {
			siblings = append(siblings, name)
		}
	}
	return func(file string) bool {
		holders, _ := owners.Names(file, libraryKind)
		return slices.ContainsFunc(holders, func(name string) bool { return slices.Contains(siblings, name) })
	}
}

func (n JSNaming) ReadWritten(args language.GenerateArgs, files []SourceFile, skip func(file string, refs []ImportRef) bool) SourceImports {
	var out SourceImports
	var refs []ImportRef
	own := make(map[string]bool)
	for _, file := range files {
		name := path.Join(args.Rel, file.Name)
		own[name] = true
		if !HasExt(file.Name, n.Exts) {
			out.Partial = true
			continue
		}
		own[ModuleIdentity(args.Rel, n.ModuleName(file.Name))] = true
		found := ParseSourceImportRefs(file.Name, file.Content, path.Dir(name))
		for _, ref := range found {
			out.Mentioned = append(out.Mentioned, ModuleNames(ref.Root)...)
		}
		if !skip(file.Name, found) {
			refs = append(refs, found...)
		}
	}
	out.Imports = WrapRefImportSet(JSImportRefs(slices.DeleteFunc(refs, func(ref ImportRef) bool {
		return ref.Relative && slices.ContainsFunc(ModuleNames(ref.Root), func(name string) bool { return own[name] })
	})))
	return out
}
