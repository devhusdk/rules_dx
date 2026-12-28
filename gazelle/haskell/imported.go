package haskell

import (
	"io/fs"
	"path"
	"path/filepath"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type importedModules struct {
	files map[string]map[string]bool
	paths map[string]bool
	err   error
}

func (m importedModules) elsewhere(module, file string) bool {
	files := m.files[module]
	return len(files) > 1 || len(files) == 1 && !files[file]
}

func readImportedModules(c *config.Config, fail common.FailFunc) importedModules {
	return common.Cached(c, "haskell_imports", "", func() importedModules {
		found := importedModules{files: make(map[string]map[string]bool), paths: make(map[string]bool)}
		found.err = common.WalkDir(c, "", func(rel string, d fs.DirEntry, err error) error {
			switch {
			case err != nil:
				return err
			case rel != "" && (common.Excluded(c, rel) || common.GitIgnored(c, rel, d.IsDir(), languageName, fail)), d.IsDir() && d.Name() == cabalBuildDir, rel != "" && strings.HasPrefix(d.Name(), "."), d.IsDir() && rel != "" && common.Exists(c, path.Join(rel, "MODULE.bazel")):
				if d.IsDir() {
					return fs.SkipDir
				}
				return nil
			case d.IsDir() || !isSupported(rel):
				return nil
			}
			if module := Identity(path.Base(rel)); strings.HasPrefix(module, cabalPathsPrefix) {
				found.paths[module] = true
			}
			content, err := common.ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(rel)))
			if err != nil {
				common.NoteSkipped(languageName, rel, err)
				return nil
			}
			for _, module := range Parse(content).Imports {
				if found.files[module] == nil {
					found.files[module] = make(map[string]bool)
				}
				found.files[module][rel] = true
			}
			return nil
		})
		return found
	})
}

func importedElsewhere(args language.GenerateArgs, rep common.Reporter) func(module, file string) bool {
	return func(module, file string) bool {
		if module == "" || module == "Main" {
			return false
		}
		found := readImportedModules(args.Config, rep.Fail)
		if found.err != nil {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: find the imports of %s: %v", languageName, args.Rel, module, found.err)
			return false
		}
		return found.elsewhere(module, path.Join(args.Rel, file))
	}
}

func sharedTests(args language.GenerateArgs, owners *common.Owners, imported func(module, file string) bool, rep common.Reporter) map[string]bool {
	shared := make(map[string]bool)
	inTest := owners.Where(func(o common.Owner) bool { return strings.HasSuffix(o.Kind, "_test") })
	for _, file := range args.RegularFiles {
		if !IsTestSource(file) || inTest[file] {
			continue
		}
		content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, file)
		if ok && imported(ParseModule(content), file) {
			shared[file] = true
		}
	}
	return shared
}
