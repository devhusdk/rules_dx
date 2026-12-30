package d

import (
	"fmt"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const stringImportGroup = "string_imports"

func (d *dubConfig) stringImportDirs() []string {
	written := d.project.StringImportPaths
	if len(written) == 0 {
		written = []string{"views"}
	}
	dirs := make([]string, 0, len(written))
	for _, dir := range written {
		if joined := path.Join(d.rel, dir); joined != "." {
			dirs = append(dirs, joined)
		} else {
			dirs = append(dirs, "")
		}
	}
	return dirs
}

func addStringImportGroup(args language.GenerateArgs, res language.GenerateResult) language.GenerateResult {
	dub := dubOf(args.Config)
	if dub == nil || dub.project == nil || !slices.Contains(dub.stringImportDirs(), args.Rel) {
		return res
	}
	if _, compiled := dub.importRootOf(args.Rel); compiled {
		return res
	}
	if slices.ContainsFunc(res.Gen, func(r *rule.Rule) bool { return r.Name() == stringImportGroup }) {
		return res
	}
	old := common.ExistingRule(args.File, "filegroup", stringImportGroup)
	if old != nil && old.Attr("srcs") != nil {
		return res
	}
	r := rule.NewRule("filegroup", stringImportGroup)
	r.SetAttr("srcs", common.AllFilesGlob(args))
	r.SetAttr("visibility", []string{"//" + dub.rel + ":__subpackages__"})
	res.Gen = append(res.Gen, r)
	res.Imports = append(res.Imports, nil)
	return res
}

type stringImports struct {
	files []string
	dirs  []string
}

func dubStringImports(args language.GenerateArgs, refs map[string][]string) stringImports {
	var found stringImports
	dub := dubOf(args.Config)
	if dub == nil || dub.project == nil {
		return found
	}
	for _, src := range slices.Sorted(maps.Keys(refs)) {
		refs[src] = slices.DeleteFunc(slices.Clone(refs[src]), func(raw string) bool {
			if slices.Contains(args.RegularFiles, path.Join(path.Dir(src), raw)) {
				return false
			}
			for _, dir := range dub.stringImportDirs() {
				if common.IsFile(args.Config, path.Join(dir, raw)) {
					return found.add(args, dub, dir, raw)
				}
			}
			return false
		})
	}
	slices.Sort(found.files)
	slices.Sort(found.dirs)
	found.files = slices.Compact(found.files)
	found.dirs = slices.Compact(found.dirs)
	return found
}

func (s *stringImports) add(args language.GenerateArgs, dub *dubConfig, dir, raw string) bool {
	rel, err := filepath.Rel(filepath.FromSlash(path.Join(".", args.Rel)), filepath.FromSlash(path.Join(".", dir)))
	if err != nil {
		return false
	}
	rel = filepath.ToSlash(rel)
	file := path.Join(rel, raw)
	switch {
	case rel != ".." && !strings.HasPrefix(rel, "../"):
		for parent := path.Dir(file); parent != "."; parent = path.Dir(parent) {
			if common.IsPackage(args.Config, path.Join(args.Rel, parent)) {
				return false
			}
		}
		s.files = append(s.files, file)
	default:
		if _, compiled := dub.importRootOf(dir); compiled {
			return false
		}
		s.files = append(s.files, "//"+dir+":"+stringImportGroup)
	}
	if rel != "." {
		s.dirs = append(s.dirs, rel)
	}
	return true
}

func isStringImportGroup(entry string) bool {
	return strings.HasPrefix(entry, "//") && strings.HasSuffix(entry, ":"+stringImportGroup)
}

func ownsStringSrcs(tracked []string) common.EntryOwner {
	files := common.OwnsFileRef(tracked)
	return func(entry string, kind common.EntryKind) bool {
		return files(entry, kind) || isStringImportGroup(entry)
	}
}

func ownsStringImports(entry string, kind common.EntryKind) bool {
	return kind == common.MissingEntry || strings.HasPrefix(entry, "../")
}

func inheritStringImports(entries *common.Entries, lib, test *rule.Rule) {
	for attr, owns := range map[string]common.EntryOwner{
		"string_imports": ownsStringImports,
		"string_srcs":    ownsStringSrcs(lib.AttrStrings("srcs")),
	} {
		values := lib.AttrStrings(attr)
		inherited := lib.Attr(attr)
		if old := entries.Existing(lib); old != nil && old.Attr(attr) != nil {
			inherited = old.Attr(attr)
			if !common.KeptAttr(old, attr) {
				inherited = entries.Merge(inherited, values, owns)
			}
		}
		entries.SetInherited(test, attr, inherited, values, owns)
	}
}

func trackStringImports(args language.GenerateArgs, r *rule.Rule, contents map[string][]byte, srcs *dirSources) error {
	entries := common.NewEntries(args, dKinds)
	if entries.Kept(r, "string_srcs") {
		return nil
	}
	binary := r.Kind() == BinaryKind
	refs := make(map[string][]string, len(contents))
	written := make(map[string][]string, len(contents))
	for _, src := range slices.Sorted(maps.Keys(contents)) {
		info, err := srcs.analyze(contents[src])
		if err == nil && !binary {
			err = info.StringImportErr
		}
		if err != nil {
			return fmt.Errorf("%s: %v; use a string literal or write this %s by hand and add # gazelle:exclude", src, err, r.Kind())
		}
		refs[src] = info.StringImports
		written[src] = info.StringImports
		if binary {
			refs[src] = slices.DeleteFunc(slices.Clone(info.StringImports), func(ref string) bool { return strings.ContainsAny(path.Clean(ref), "/\\") })
		}
	}
	found := dubStringImports(args, written)
	for src := range refs {
		refs[src] = slices.DeleteFunc(slices.Clone(refs[src]), func(ref string) bool { return !slices.Contains(written[src], ref) })
	}
	files, err := entries.FileRefs(r, "string_srcs", nil, refs)
	if err != nil {
		if hinted := dubStringImport(args, r.Kind(), refs); hinted != nil {
			return hinted
		}
		return err
	}
	files = append(files, found.files...)
	slices.Sort(files)
	entries.Set(r, "string_srcs", slices.Compact(files), ownsStringSrcs(append(r.AttrStrings("srcs"), r.AttrString("main"))))
	if !entries.Kept(r, "string_imports") {
		entries.Set(r, "string_imports", found.dirs, ownsStringImports)
	}
	return nil
}

func dubStringImport(args language.GenerateArgs, kind string, refs map[string][]string) error {
	dub := dubOf(args.Config)
	if dub == nil || dub.project == nil {
		return nil
	}
	for _, src := range slices.Sorted(maps.Keys(refs)) {
		for _, raw := range refs[src] {
			if slices.Contains(args.RegularFiles, path.Join(path.Dir(src), raw)) {
				continue
			}
			for _, dir := range dub.stringImportDirs() {
				if found := path.Join(dir, raw); common.IsFile(args.Config, found) {
					return fmt.Errorf("%s reads %q from the DUB string import path at %s, which generation does not support; write this %s by hand and add # gazelle:exclude", src, raw, found, kind)
				}
			}
		}
	}
	return nil
}
