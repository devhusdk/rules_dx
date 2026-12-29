package php

import (
	"path"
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
	return indexedIn(c, ix, dev.dir, laravelFolders)
}
