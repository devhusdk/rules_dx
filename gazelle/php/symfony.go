package php

import (
	"fmt"
	"log"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	symfonyTestNamespace = `Symfony\Bundle\FrameworkBundle\Test\`
	symfonyBundles       = "config/bundles.php"
)

var (
	symfonyTestCases    = []string{symfonyTestNamespace + "KernelTestCase", symfonyTestNamespace + "WebTestCase"}
	symfonyCodeFolders  = []string{"config", "migrations", "src", "translations"}
	symfonyDataFolders  = []string{"assets", "config", "templates", "translations"}
	symfonyProjectFiles = []string{".env", ".env.test", composerManifest}
	placeholders        = []string{".gitignore", ".gitkeep"}
)

type symfonyApplication struct {
	loaded, reads, packages []string
}

func symfonyApp(c *config.Config, ix *resolve.RuleIndex, rel string, imports []string) symfonyApplication {
	var app symfonyApplication
	if !slices.ContainsFunc(symfonyTestCases, func(name string) bool { return slices.Contains(imports, name) }) {
		return app
	}
	dev, err := nearestComposerDev(c, rel)
	if err != nil || !common.IsFile(c, path.Join(dev.dir, symfonyBundles)) {
		return app
	}
	app.loaded = indexedIn(c, ix, dev.dir, symfonyCodeFolders)
	app.packages = dev.requires
	for _, name := range symfonyProjectFiles {
		app.reads = append(app.reads, path.Join(dev.dir, name))
	}
	for _, file := range treeFiles(c, dev.dir, symfonyDataFolders, func(name string) bool {
		base := path.Base(name)
		return !isSupported(name) && !strings.HasPrefix(base, ".") && !slices.Contains(c.ValidBuildFileNames, base)
	}) {
		app.reads = append(app.reads, path.Join(dev.dir, file))
	}
	for _, file := range treeFiles(c, dev.dir, symfonyCodeFolders, func(name string) bool {
		return slices.Contains(placeholders, path.Base(name))
	}) {
		app.reads = append(app.reads, path.Join(dev.dir, file))
	}
	fail := func(pkg common.PackageRef, format string, args ...any) {
		common.Errors.Add(common.GenerationError{Language: languageName, Package: pkg, Message: fmt.Sprintf(format, args...)})
	}
	app.reads = filter(app.reads, func(file string) bool {
		return common.IsFile(c, file) && !common.Excluded(c, file) && !common.GitIgnored(c, file, false, languageName, fail)
	})
	return app
}

func treeFiles(c *config.Config, dir string, folders []string, keep func(name string) bool) []string {
	tree := common.SourceTree{FS: dirFS(filepath.Join(c.RepoRoot, filepath.FromSlash(dir))), Config: c, Rel: dir}
	var found []string
	for _, folder := range folders {
		files, err := tree.TreeWithPackages(folder, keep)
		if err != nil {
			log.Fatalf("php: read %s: %v", path.Join(dir, folder), err)
		}
		found = append(found, files...)
	}
	return found
}

func indexedIn(c *config.Config, ix *resolve.RuleIndex, dir string, folders []string) []string {
	var loaded []string
	for _, file := range treeFiles(c, dir, folders, isSupported) {
		spec := fileSpec(path.Join(dir, file))
		if len(ix.FindRulesByImportWithConfig(c, spec, languageName)) > 0 {
			loaded = append(loaded, spec.Imp)
		}
	}
	return loaded
}
