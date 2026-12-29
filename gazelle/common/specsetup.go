package common

import (
	"cmp"
	"fmt"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const (
	angularWorkspaceFile = "angular.json"
	angularUnitTest      = "@angular/build:unit-test"
	angularSpecConfig    = "tsconfig.spec.json"
	vitestGlobalTypes    = "vitest/globals"

	SpecConfigName = "tsconfig_spec"
)

var specTestExts = []string{".ts", ".tsx", ".mts", ".cts"}

var angularResource = regexp.MustCompile("\\b(?:templateUrl|styleUrl)\\s*:\\s*[\"'`]([^\"'`\n]+)[\"'`]|\\bstyleUrls\\s*:\\s*\\[([^\\]]*)\\]")

type SpecSetup struct {
	Angular bool
	Globals bool
	Dir     string
	Config  string
	covered string
}

type angularWorkspace struct {
	Projects map[string]struct {
		Root      string         `json:"root"`
		Architect angularTargets `json:"architect"`
		Targets   angularTargets `json:"targets"`
	} `json:"projects"`
}

type angularTargets struct {
	Test *struct {
		Builder string `json:"builder"`
		Options struct {
			Runner   string `json:"runner"`
			TSConfig string `json:"tsConfig"`
		} `json:"options"`
	} `json:"test"`
}

func NearestSpecSetup(c *config.Config, rel string) (SpecSetup, error) {
	type result struct {
		setup SpecSetup
		err   error
	}
	found := Cached(c, "spec setup", rel, func() result {
		setup, err := specSetup(c, rel)
		return result{setup, err}
	})
	return found.setup, found.err
}

func (s SpecSetup) Covers(c *config.Config, file string) (bool, error) {
	if s.covered == "" || !HasExt(file, specTestExts) || s.Dir != "" && !strings.HasPrefix(file, s.Dir+"/") {
		return false, nil
	}
	return TSConfigCovers(c, s.Dir, s.covered, file)
}

func (s SpecSetup) acceptsSpec(c *config.Config, file string) (bool, error) {
	stem := strings.TrimSuffix(file, path.Ext(file))
	if !strings.HasSuffix(stem, ".spec") || !HasExt(file, specTestExts) {
		return false, nil
	}
	if s.Angular {
		return true, nil
	}
	return s.Covers(c, file)
}

func specSetup(c *config.Config, rel string) (SpecSetup, error) {
	project, angular, err := angularProject(c, rel)
	if err != nil {
		return SpecSetup{}, err
	}
	if angular {
		setup := SpecSetup{Angular: true, Globals: true}
		file := cmp.Or(project.tsConfig, path.Join(project.root, angularSpecConfig))
		if IsFile(c, file) {
			dir, name := path.Split(file)
			setup.Dir, setup.Config = strings.TrimSuffix(dir, "/"), name
			setup.covered = name
		}
		return setup, nil
	}
	dir, ok := NearestDir(c, rel, tsConfigName)
	if !ok {
		return SpecSetup{}, nil
	}
	doc, err := readTSConfig(c, filepath.Join(c.RepoRoot, filepath.FromSlash(dir), tsConfigName))
	if err != nil {
		return SpecSetup{}, tsConfigError("//"+path.Join(dir, tsConfigName), err)
	}
	source := cmp.Or(doc.source, tsConfigName)
	names := []string{source}
	for _, reference := range doc.references {
		name := path.Clean(reference.Path)
		if name != source && !strings.Contains(name, "/") && IsFile(c, path.Join(dir, name)) {
			names = append(names, name)
		}
	}
	for _, name := range names {
		options, loadErr := loadTSConfig(c, filepath.Join(c.RepoRoot, filepath.FromSlash(dir), name), map[string]bool{})
		if loadErr != nil {
			return SpecSetup{}, tsConfigError("//"+path.Join(dir, name), loadErr)
		}
		if !slices.Contains(options.types, vitestGlobalTypes) {
			continue
		}
		setup := SpecSetup{Globals: true, Dir: dir, covered: name}
		if name != source {
			setup.Config = name
		}
		return setup, nil
	}
	return SpecSetup{}, nil
}

type angularTestProject struct {
	root, tsConfig string
}

func angularProject(c *config.Config, rel string) (angularTestProject, bool, error) {
	dir, ok := NearestDir(c, rel, angularWorkspaceFile)
	if !ok {
		return angularTestProject{}, false, nil
	}
	file := path.Join(dir, angularWorkspaceFile)
	data, err := ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(file)))
	if err != nil {
		return angularTestProject{}, false, err
	}
	var workspace angularWorkspace
	if err = UnmarshalJSONC(data, &workspace); err != nil {
		return angularTestProject{}, false, fmt.Errorf("//%s: %w", file, err)
	}
	var found angularTestProject
	matched, unitTest := -1, false
	for _, project := range workspace.Projects {
		root := path.Join(dir, project.Root)
		if root == "." {
			root = ""
		}
		if root != "" && rel != root && !strings.HasPrefix(rel, root+"/") || len(root) <= matched {
			continue
		}
		matched, unitTest, found = len(root), false, angularTestProject{root: root}
		test := cmp.Or(project.Architect.Test, project.Targets.Test)
		if test == nil || test.Builder != angularUnitTest || test.Options.Runner == "karma" {
			continue
		}
		unitTest = true
		if test.Options.TSConfig != "" {
			found.tsConfig = path.Join(dir, test.Options.TSConfig)
		}
	}
	return found, unitTest, nil
}

func AngularResources(c *config.Config, rel string, content []byte) ([]string, error) {
	setup, err := NearestSpecSetup(c, rel)
	if err != nil || !setup.Angular {
		return nil, err
	}
	var specs []string
	for _, match := range angularResource.FindAllSubmatch(content, -1) {
		names := []string{string(match[1])}
		if len(match[2]) > 0 {
			names = quotedFiles(match[2])
		}
		for _, name := range names {
			if name == "" {
				continue
			}
			if !isRelativeSpec(name) {
				name = "./" + name
			}
			specs = append(specs, name)
		}
	}
	return specs, nil
}
