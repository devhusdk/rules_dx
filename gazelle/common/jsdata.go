package common

import (
	"bytes"
	"io/fs"
	"path"
	"path/filepath"
	"slices"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"
)

const (
	jsonExt          = ".json"
	importedDataKind = "imported-data"
)

type dataImports struct {
	files map[string]bool
	err   error
}

// Why: a data file's library must be generated where the file is, which Gazelle visits before or after its importers.
func importedData(c *config.Config) (map[string]bool, error) {
	found := Cached(c, importedDataKind, "", func() dataImports {
		imported := make(map[string]bool)
		scripts := slices.Concat(JSModuleExts, componentExts)
		err := WalkDir(c, "", func(rel string, d fs.DirEntry, err error) error {
			switch {
			case err != nil:
				return err
			case d.IsDir() && (d.Name() == "node_modules" || d.Name() == ".git"):
				return fs.SkipDir
			case !d.Type().IsRegular() || !HasExt(rel, scripts):
				return nil
			}
			content, err := ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(rel)))
			if err != nil || !bytes.Contains(content, []byte(jsonExt)) {
				return err
			}
			parse := ParseImportRefs
			if HasExt(rel, componentExts) {
				parse = ParseScriptImports
			}
			for _, ref := range parse(content, path.Dir(rel)) {
				if ref.Relative && ref.Ext == jsonExt {
					imported[ref.Root] = true
				}
			}
			return nil
		})
		return dataImports{imported, err}
	})
	return found.files, found.err
}

func ImportedDataLibraries(args language.GenerateArgs, kinds map[string]rule.KindInfo, kind string) ([]*rule.Rule, error) {
	var libraries []*rule.Rule
	var owners *Owners
	for _, file := range args.RegularFiles {
		if path.Ext(file) != jsonExt || file == "package.json" {
			continue
		}
		imported, err := importedData(args.Config)
		if err != nil {
			return nil, err
		}
		if !imported[path.Join(args.Rel, file)] {
			continue
		}
		stem, err := Normalize(Stem(file, []string{jsonExt}))
		if err != nil {
			return nil, err
		}
		name := stem + "_json"
		if owners == nil {
			owners = FileOwners(args, kinds)
		}
		if slices.ContainsFunc(owners.Of(file), func(o Owner) bool { return o.Name != name }) || owners.Hidden(file, kind, name) {
			continue
		}
		library := rule.NewRule(kind, name)
		library.SetAttr("srcs", []string{file})
		libraries = append(libraries, library)
	}
	return libraries, nil
}
