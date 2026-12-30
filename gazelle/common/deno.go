package common

import (
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	DenoLibraryKind = "deno_library"
	DenoTestKind    = "deno_test"

	denoLockFile    = "deno.lock"
	denoLibraryName = "deno"
	denoConfigName  = "deno_config"
)

var denoConfigs = []string{"deno.json", "deno.jsonc"}

func DenoKinds() map[string]rule.KindInfo {
	attrs := map[string]bool{"config": true, "data": true, "deps": true, "lock": true, "srcs": true}
	info := rule.KindInfo{
		MatchAttrs:     []string{"srcs"},
		NonEmptyAttrs:  map[string]bool{"config": true, "srcs": true},
		MergeableAttrs: attrs,
	}
	return map[string]rule.KindInfo{DenoLibraryKind: info, DenoTestKind: info}
}

type denoProject struct {
	dir    string
	config string
}

func nearestDenoProject(c *config.Config, rel string) (denoProject, bool) {
	for dir := range Ancestors(rel) {
		if IsFile(c, path.Join(dir, npmManifestFile)) {
			break
		}
		for _, name := range denoConfigs {
			if IsFile(c, path.Join(dir, name)) {
				return denoProject{dir, name}, true
			}
		}
	}
	return denoProject{}, false
}

func RunByDeno(c *config.Config, rel string) bool {
	_, ok := nearestDenoProject(c, rel)
	return ok
}

func denoSources(files []string) []string {
	var sources []string
	for _, name := range files {
		if slices.Contains(JSModuleExts, path.Ext(name)) {
			sources = append(sources, name)
		}
	}
	slices.Sort(sources)
	return sources
}

func isDenoTest(rel, name string) bool {
	stem := strings.TrimSuffix(name, path.Ext(name))
	return stem == "test" || strings.HasSuffix(stem, ".test") || strings.HasSuffix(stem, "_test") || path.Base(rel) == "__tests__"
}

type denoImports struct {
	config *config.Config
	rel    string
	root   denoProject
	alias  map[string]string
}

func readDenoImports(c *config.Config, rel string, root denoProject) (denoImports, error) {
	found := denoImports{config: c, rel: rel, root: root}
	content, err := ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(path.Join(root.dir, root.config))))
	if err != nil {
		return found, err
	}
	var parsed struct {
		Imports map[string]string `json:"imports"`
	}
	if err = UnmarshalJSONC(content, &parsed); err != nil {
		return found, err
	}
	found.alias = parsed.Imports
	return found, nil
}

func (i denoImports) file(spec string) (string, bool) {
	if isRelativeSpec(spec) {
		return path.Join(i.rel, spec), true
	}
	keys := slices.Sorted(maps.Keys(i.alias))
	slices.Reverse(keys)
	for _, key := range keys {
		rest, under := strings.CutPrefix(spec, key)
		if !under || rest != "" && !strings.HasSuffix(key, "/") {
			continue
		}
		if target := i.alias[key]; isRelativeSpec(target) {
			return path.Join(i.root.dir, target, rest), true
		}
		break
	}
	return "", false
}

func (i denoImports) of(sources []string) (deps, data []string, err error) {
	for _, src := range sources {
		content, readErr := ReadSource(filepath.Join(i.config.RepoRoot, filepath.FromSlash(path.Join(i.rel, src))))
		if readErr != nil {
			return nil, nil, readErr
		}
		for _, ref := range ParseImportRefs(content, i.rel) {
			file, local := i.file(ref.Spec)
			if !local || !IsFile(i.config, file) {
				continue
			}
			dir := path.Dir(file)
			if dir == "." {
				dir = ""
			}
			switch {
			case !slices.Contains(JSModuleExts, path.Ext(file)):
				name := path.Base(file)
				if dir != i.rel && ref.Relative && ref.Ext == jsonExt {
					stem, stemErr := Normalize(Stem(name, []string{jsonExt}))
					if stemErr != nil {
						return nil, nil, stemErr
					}
					name = stem + "_json"
				}
				data = append(data, label.New("", dir, name).Rel("", i.rel).String())
			case dir != i.rel && RunByDeno(i.config, dir):
				deps = append(deps, label.New("", dir, denoLibraryName).Rel("", i.rel).String())
			}
		}
	}
	return deps, data, nil
}

func denoHub(c *config.Config, lock string) (string, bool) {
	for _, tag := range ModuleTags(c.RepoRoot) {
		extension := tag.Extension
		if extension.Module != rulesDxModule || extension.File != "//javascript:extensions.bzl" || extension.Name != "deno" || tag.Class != "lock" {
			continue
		}
		written, _ := tag.String("lock")
		if file, local := tag.LocalFile(written); local && file == lock {
			name, _ := tag.String("name")
			return tag.Imported(name)
		}
	}
	return "", false
}

func sortedLabels(labels []string) []string {
	slices.Sort(labels)
	return slices.Compact(labels)
}

func denoRule(kind, name string, srcs, deps, data []string) *rule.Rule {
	r := rule.NewRule(kind, name)
	if len(srcs) > 0 {
		r.SetAttr("srcs", srcs)
	}
	if len(data) > 0 {
		r.SetAttr("data", sortedLabels(data))
	}
	if len(deps) > 0 {
		r.SetAttr("deps", sortedLabels(deps))
	}
	if kind == DenoLibraryKind {
		r.SetAttr("visibility", []string{"//visibility:public"})
	}
	return r
}

func denoConfigRule(c *config.Config, root denoProject) *rule.Rule {
	r := denoRule(DenoLibraryKind, denoConfigName, nil, nil, nil)
	r.SetAttr("config", root.config)
	lock := path.Join(root.dir, denoLockFile)
	if !IsFile(c, lock) {
		return r
	}
	r.SetAttr("lock", denoLockFile)
	if hub, ok := denoHub(c, lock); ok {
		r.SetAttr("deps", []string{"@" + hub + "//:deps"})
	} else {
		depNotices.add(BuildNotice{Path: lock, Message: lock + " has no repository for its remote modules; declare deno.lock(name, lock) of @rules_dx//javascript:extensions.bzl in MODULE.bazel and import it with use_repo"})
	}
	return r
}

func DenoRules(args language.GenerateArgs) ([]*rule.Rule, error) {
	root, ok := nearestDenoProject(args.Config, args.Rel)
	if !ok {
		return nil, nil
	}
	var rules []*rule.Rule
	if args.Rel == root.dir {
		rules = append(rules, denoConfigRule(args.Config, root))
	}
	sources := denoSources(args.RegularFiles)
	if len(sources) == 0 {
		return rules, nil
	}
	imports, err := readDenoImports(args.Config, args.Rel, root)
	if err != nil {
		return nil, err
	}
	shared := label.New("", root.dir, denoConfigName).Rel("", args.Rel).String()
	var library, tests []string
	for _, src := range sources {
		if isDenoTest(args.Rel, src) {
			tests = append(tests, src)
		} else {
			library = append(library, src)
		}
	}
	if len(library) > 0 {
		deps, data, libraryErr := imports.of(library)
		if libraryErr != nil {
			return nil, libraryErr
		}
		rules = append(rules, denoRule(DenoLibraryKind, denoLibraryName, library, append(deps, shared), data))
	}
	names := map[string]bool{denoLibraryName: true, denoConfigName: true}
	for _, src := range tests {
		deps, data, testErr := imports.of([]string{src})
		if testErr != nil {
			return nil, testErr
		}
		if len(library) > 0 {
			deps = append(deps, ":"+denoLibraryName)
		}
		name := strings.ReplaceAll(strings.TrimSuffix(src, path.Ext(src)), ".", "_")
		if names[name] {
			name += "_" + strings.TrimPrefix(path.Ext(src), ".")
		}
		names[name] = true
		rules = append(rules, denoRule(DenoTestKind, name, []string{src}, append(deps, shared), data))
	}
	return rules, nil
}
