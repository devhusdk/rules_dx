package common

import (
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/buildtools/build"
)

const (
	ImportedFilesName = "imported_files"

	runtimeFilesKey = "dx_runtime_files"
)

var importedDataKinds = slices.Concat([]string{"javascript_library", "zig_test"}, componentLibraries, typescriptKinds)

var quotedFile = regexp.MustCompile("[\"'`]([^\"'`\n]+\\.\\w+(?:[?#][^\"'`\n]*)?)[\"'`]")

func IsScript(name string) bool { return HasExt(name, JSModuleExts) }

func ImportsFiles(name string) bool { return IsScript(name) || HasExt(name, assetComponentExts) }

func VitestSnapshot(script string) string {
	return path.Join(path.Dir(script), "__snapshots__", path.Base(script)+".snap")
}

func ImportedFiles(c *config.Config, paths *TSPaths, script string) ([]string, error) {
	content, err := ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(script)))
	if err != nil {
		return nil, err
	}
	files, err := namedImports(c, paths, script, content)
	if err != nil {
		return nil, err
	}
	read, err := readFiles(c, script, content)
	if err != nil {
		return nil, err
	}
	for _, file := range read {
		if !slices.Contains(files, file) {
			files = append(files, file)
		}
	}
	return files, nil
}

func ReadFiles(c *config.Config, script string) ([]string, error) {
	content, err := ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(script)))
	if err != nil {
		return nil, err
	}
	return readFiles(c, script, content)
}

func readFiles(c *config.Config, script string, content []byte) ([]string, error) {
	var files []string
	for _, found := range JSOwnPaths(content) {
		file := path.Join(path.Dir(script), found)
		if rest, ok := strings.CutPrefix(found, workingDir); ok {
			file = path.Join(projectDir(c, script), strings.TrimPrefix(rest, "/"))
		}
		if strings.HasPrefix(file, "../") || file == script || slices.Contains(files, file) || HasExt(file, JSModuleExts) || path.Ext(file) == jsonExt || slices.Contains(c.ValidBuildFileNames, path.Base(file)) {
			continue
		}
		exists, folder, kindErr := pathKind(c, file)
		if kindErr != nil {
			return nil, kindErr
		}
		if exists && !folder {
			files = append(files, file)
		}
	}
	return files, nil
}

func projectDir(c *config.Config, script string) string {
	for dir := range Parents(script) {
		if IsFile(c, path.Join(dir, "package.json")) {
			return dir
		}
	}
	return ""
}

func namedImports(c *config.Config, paths *TSPaths, script string, content []byte) ([]string, error) {
	dir := path.Dir(script)
	files, err := importedFiles(c, paths, dir, quotedFiles(content))
	// Why: a component template imports the files it names, so there is no parse that could narrow them down.
	if err != nil || len(files) == 0 || HasExt(script, assetComponentExts) {
		return files, err
	}
	var specs []string
	for _, ref := range ParseImportRefs(content, dir) {
		specs = append(specs, ref.Spec)
	}
	rel := dir
	if rel == "." {
		rel = ""
	}
	resources, err := AngularResources(c, rel, content)
	if err != nil {
		return nil, err
	}
	specs = append(specs, resources...)
	return importedFiles(c, paths, dir, specs)
}

func quotedFiles(content []byte) []string {
	var specs []string
	for _, quoted := range quotedFile.FindAllSubmatch(content, -1) {
		specs = append(specs, string(quoted[1]))
	}
	return specs
}

func importedFiles(c *config.Config, paths *TSPaths, dir string, specs []string) ([]string, error) {
	var files []string
	for _, spec := range specs {
		if strings.HasPrefix(spec, "//") {
			continue
		}
		spec, _, _ = strings.Cut(spec, "?")
		if fragment := strings.LastIndex(spec, "#"); fragment > 0 {
			spec = spec[:fragment]
		}
		ext := path.Ext(spec)
		if ext == "" || ext == jsonExt || slices.Contains(refSetExts, ext) {
			continue
		}
		candidates := paths.Candidates(spec)
		switch {
		case strings.HasPrefix(spec, "/"):
			candidates = servedFiles(c, dir, strings.TrimPrefix(path.Clean(spec), "/"))
		case isRelativeSpec(spec):
			candidates = []string{path.Join(dir, spec)}
		}
		for _, file := range candidates {
			if strings.HasPrefix(file, "../") {
				continue
			}
			exists, folder, err := pathKind(c, file)
			if err != nil {
				return nil, err
			}
			if exists && !folder {
				if !slices.Contains(files, file) {
					files = append(files, file)
				}
				break
			}
		}
	}
	return files, nil
}

func servedFiles(c *config.Config, dir, file string) []string {
	if dir == "." {
		dir = ""
	}
	project, found := NearestDir(c, dir, "package.json")
	if !found {
		return []string{file}
	}
	return []string{path.Join(project, "public", file), path.Join(project, file), file}
}

func NearestTSPaths(c *config.Config, rel string) (*TSPaths, error) {
	type result struct {
		paths *TSPaths
		err   error
	}
	if rel == "." {
		rel = ""
	}
	found := Cached(c, "nearest tsconfig paths", rel, func() result {
		for dir := range Ancestors(rel) {
			if paths, ok, err := LoadTSPaths(c, dir); ok || err != nil {
				return result{paths, err}
			}
		}
		return result{}
	})
	return found.paths, found.err
}

// Why: dx lists only files and groups of files here, so any other target was written by hand.
func listsImports(value build.Expr) bool {
	list, literal := value.(*build.ListExpr)
	return literal && !slices.ContainsFunc(list.List, func(item build.Expr) bool {
		entry, text := item.(*build.StringExpr)
		return !text || isLabel(entry.Value) && CanonicalLabel(label.Label{}, entry.Value).Name != ImportedFilesName
	})
}

func WithData(info rule.KindInfo) rule.KindInfo {
	info.MergeableAttrs["data"], info.ResolveAttrs["data"] = true, true
	return info
}

func CarryData(file *rule.File, rules []*rule.Rule, kinds ...string) {
	for _, r := range rules {
		if slices.Contains(kinds, r.Kind()) {
			CarryAttr(file, r, "data")
		}
	}
}

type RuntimeFiles func(c *config.Config) (files []string, stale func(dep label.Label) bool)

// Why: the data of these kinds also holds what the sources import, and resolving writes it.
func PlanRuntimeFiles(r *rule.Rule, plan RuntimeFiles) { r.SetPrivateAttr(runtimeFilesKey, plan) }

func plannedRuntimeFiles(c *config.Config, r *rule.Rule) (files []string, stale func(dep label.Label) bool) {
	if plan := As[RuntimeFiles](r.PrivateAttr(runtimeFilesKey)); plan != nil {
		return plan(c)
	}
	return nil, func(label.Label) bool { return false }
}
