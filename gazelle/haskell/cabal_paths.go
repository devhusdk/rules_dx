package haskell

import (
	"path"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	cabalBuildDir    = "dist-newstyle"
	cabalPathsPrefix = "Paths_"
	cabalPathsHint   = "Cabal makes this module from the .cabal file of the package, and no .cabal file here has that name; for a package.yaml without one, `dx init --apply` writes it"
)

func cabalPathsModule(cabalFile string) string {
	name := cabalFile[strings.LastIndexAny(cabalFile, "/:")+1:]
	return cabalPathsPrefix + strings.ReplaceAll(strings.TrimSuffix(name, cabalExt), "-", "_")
}

func addCabalPaths(args language.GenerateArgs, result *language.GenerateResult, rep common.Reporter) {
	present := make(map[string]bool)
	for _, file := range args.RegularFiles {
		if path.Ext(file) != cabalExt {
			continue
		}
		present[file] = true
		module := cabalPathsModule(file)
		found := readImportedModules(args.Config, rep.Fail)
		if found.err != nil {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: find the imports of %s: %v", languageName, args.Rel, module, found.err)
			return
		}
		if len(found.files[module]) == 0 || found.paths[module] {
			continue
		}
		name := strings.TrimSuffix(path.Base(file), cabalExt)
		r := rule.NewRule(CabalPathsKind, strings.ReplaceAll(name, "-", "_")+"_paths")
		r.SetAttr("src", file)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, nil)
	}
	if args.File == nil {
		return
	}
	for _, r := range args.File.Rules {
		if r.Kind() != CabalPathsKind {
			continue
		}
		if file, local := common.LocalSource(args.Rel, r.AttrString("src")); local && !present[file] {
			result.Empty = append(result.Empty, rule.NewRule(CabalPathsKind, r.Name()))
		}
	}
}

func (l *haskellLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != CabalPathsKind {
		return l.SingleLang.Imports(c, r, f)
	}
	return []resolve.ImportSpec{{Lang: languageName, Imp: cabalPathsModule(r.AttrString("src"))}}
}
