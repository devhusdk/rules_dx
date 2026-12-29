package php

import (
	"encoding/json"
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const composerManifest = "composer.json"

type pathList []string

func (l *pathList) UnmarshalJSON(data []byte) error {
	var one string
	if json.Unmarshal(data, &one) == nil {
		*l = pathList{one}
		return nil
	}
	return json.Unmarshal(data, (*[]string)(l))
}

type namespacePaths []string

func (n *namespacePaths) UnmarshalJSON(data []byte) error {
	var list []pathList
	if json.Unmarshal(data, &list) == nil {
		*n = namespacePaths(slices.Concat(list...))
		return nil
	}
	var byPrefix map[string]pathList
	if err := json.Unmarshal(data, &byPrefix); err != nil {
		return err
	}
	for _, paths := range byPrefix {
		*n = append(*n, paths...)
	}
	return nil
}

type autoloadPaths struct {
	PSR4     namespacePaths `json:"psr-4"`
	PSR0     namespacePaths `json:"psr-0"`
	Classmap []string       `json:"classmap"`
	Files    []string       `json:"files"`
}

func (a autoloadPaths) folders() []string {
	return slices.Concat[[]string](a.PSR4, a.PSR0, a.Classmap)
}

type composerDev struct {
	dir              string
	autoload, always autoloadPaths
	bin              []string
	requires         []string
	err              error
}

func nearestComposerDev(c *config.Config, rel string) (composerDev, error) {
	dir, found := common.NearestDir(c, rel, composerManifest)
	if !found {
		return composerDev{}, nil
	}
	dev := common.Cached(c, "php_autoload_dev", dir, func() composerDev {
		var manifest struct {
			Autoload    autoloadPaths `json:"autoload"`
			AutoloadDev autoloadPaths `json:"autoload-dev"`
			Bin         pathList      `json:"bin"`
			Require     packageNames  `json:"require"`
			RequireDev  packageNames  `json:"require-dev"`
		}
		err := common.ReadManifest(c.RepoRoot, path.Join(dir, composerManifest), func(content []byte) error {
			return json.Unmarshal(content, &manifest)
		})
		return composerDev{dir: dir, autoload: manifest.AutoloadDev, always: manifest.Autoload, bin: manifest.Bin, requires: slices.Concat(manifest.Require, manifest.RequireDev), err: err}
	})
	return dev, dev.err
}

type packageNames []string

func (n *packageNames) UnmarshalJSON(content []byte) error {
	var versions map[string]string
	if err := json.Unmarshal(content, &versions); err != nil {
		return err
	}
	*n = slices.Sorted(maps.Keys(versions))
	return nil
}

func (d composerDev) runs(file string) bool {
	return slices.ContainsFunc(d.bin, func(name string) bool { return path.Join(d.dir, name) == file })
}

func (d composerDev) covers(rel string) bool {
	return slices.ContainsFunc(d.autoload.folders(), func(name string) bool {
		if path.Clean(name) == "." {
			return false
		}
		return strings.HasPrefix(rel+"/", path.Join(d.dir, name)+"/")
	})
}

func (d composerDev) holdsTests(rel string) bool {
	below, inside := strings.CutPrefix(rel+"/", strings.TrimPrefix(d.dir+"/", "/"))
	return d.covers(rel) || inside && slices.ContainsFunc(strings.Split(below, "/"), func(dir string) bool { return slices.Contains(testDirs, dir) })
}

func (d composerDev) files() []string {
	return slices.Concat(d.join(d.always.Files), d.devFiles())
}

func (d composerDev) devFiles() []string {
	return d.join(d.autoload.Files)
}

func (d composerDev) productionFiles() []string {
	return d.join(d.always.Files)
}

func (d composerDev) join(names []string) []string {
	files := make([]string, 0, len(names))
	for _, name := range names {
		files = append(files, path.Join(d.dir, name))
	}
	return files
}

func filesIn(listed []string, rel string, srcs []string) []string {
	var files []string
	for _, name := range listed {
		named := func(src string) bool { return path.Join(rel, src) == name }
		if i := slices.IndexFunc(srcs, named); i >= 0 {
			files = append(files, srcs[i])
		}
	}
	return files
}
