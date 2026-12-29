package php

import (
	"log"
	"path"
	"path/filepath"
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	laravelTestCase  = `Illuminate\Foundation\Testing\TestCase`
	laravelBootstrap = "bootstrap/app.php"
)

var laravelFolders = []string{"app", "bootstrap", "config", "database/migrations", "lang", "resources/views", "routes"}

func laravelFiles(c *config.Config, ix *resolve.RuleIndex, rel string, imports []string) []string {
	if !slices.Contains(imports, laravelTestCase) {
		return nil
	}
	dev, err := nearestComposerDev(c, rel)
	if err != nil || !common.IsFile(c, path.Join(dev.dir, laravelBootstrap)) {
		return nil
	}
	tree := common.SourceTree{FS: dirFS(filepath.Join(c.RepoRoot, filepath.FromSlash(dev.dir))), Config: c, Rel: dev.dir}
	var loaded []string
	for _, folder := range laravelFolders {
		files, walkErr := tree.TreeWithPackages(folder, isSupported)
		if walkErr != nil {
			log.Fatalf("php: read %s: %v", path.Join(dev.dir, folder), walkErr)
		}
		for _, file := range files {
			spec := fileSpec(path.Join(dev.dir, file))
			if len(ix.FindRulesByImportWithConfig(c, spec, languageName)) > 0 {
				loaded = append(loaded, spec.Imp)
			}
		}
	}
	return loaded
}
