package python

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var testDirs = []string{"tests", "test"}

var packageRoots = newPackageRoots()

func newPackageRoots() *common.ProjectFolders {
	roots := common.NewSourceRoots(SupportedExts, nil, isTopPackage, folderNeeds)
	roots.Outside = inPackageTests
	return roots
}

func isTopPackage(c *config.Config, rel string) bool {
	return rel != "" && inPythonPackage(c, rel) && !inPythonPackage(c, path.Dir(rel))
}

func inPackageTests(c *config.Config, rel string) bool {
	for dir := range common.Ancestors(rel) {
		if isTopPackage(c, dir) {
			return false
		}
		if slices.Contains(testDirs, path.Base(dir)) {
			return true
		}
	}
	return false
}

func folderNeeds(dir string, files []string) map[string]map[string]bool {
	if slices.ContainsFunc(files, func(name string) bool { return IsConftest(name) && strings.Contains(name, "/") }) {
		return nil
	}
	top := path.Base(filepath.ToSlash(dir))
	imports := make(map[string][]string)
	grouped := make(map[string]bool)
	modules := make(map[string]string)
	for _, name := range files {
		if !strings.HasSuffix(name, ".py") || IsTestFile(name) || IsConftest(name) {
			continue
		}
		content, err := common.ReadSource(filepath.Join(dir, filepath.FromSlash(name)))
		if err != nil {
			continue
		}
		module := ParseModule(content)
		if unittestName(name) && module.TestCases {
			continue
		}
		parsed := module.Imports
		if path.Base(name) == "__init__.py" || highestLevel(parsed) > 0 {
			grouped[path.Dir(name)] = true
		}
		refs, err := importRefs(parsed, packageOf(name, top))
		if err != nil {
			continue
		}
		modules[strings.TrimSuffix(localModules([]string{name}, top)[0], ".__init__")] = name
		imports[name] = nil
		for _, ref := range refs {
			module := ref.Spec
			if !ref.Relative {
				module = belowPackage(module, dir)
			}
			imports[name] = append(imports[name], module)
		}
	}
	unit := func(name string) string {
		if folder := path.Dir(name); grouped[folder] {
			return folder
		}
		return name
	}
	needs := make(map[string]map[string]bool)
	for name, specs := range imports {
		from := unit(name)
		if needs[from] == nil {
			needs[from] = make(map[string]bool)
		}
		for _, spec := range specs {
			if provider, ok := providerOf(spec, modules); ok && unit(provider) != from {
				needs[from][unit(provider)] = true
			}
		}
	}
	return needs
}

func belowPackage(module, dir string) string {
	folder := "/" + strings.Trim(filepath.ToSlash(dir), "/")
	parts := strings.Split(module, ".")
	for i := range parts {
		if strings.HasSuffix(folder, "/"+path.Join(parts[:i+1]...)) {
			return strings.Join(parts[i:], ".")
		}
	}
	return ""
}

func providerOf(module string, modules map[string]string) (string, bool) {
	for module != "" {
		if name, ok := modules[module]; ok {
			return name, true
		}
		module = module[:max(strings.LastIndexByte(module, '.'), 0)]
	}
	return "", false
}
