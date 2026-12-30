package common

import (
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

//go:embed languages.json
var languagesJSON []byte

type TypesStep struct {
	Package string   `json:"package"`
	Sources []string `json:"sources"`
	Configs []string `json:"configs"`
	Modules []string `json:"modules"`
	Written []string `json:"written"`

	Aliases map[string][]string        `json:"aliases"`
	Scopes  map[string]json.RawMessage `json:"scopes"`

	TypesPackages    bool     `json:"types_packages"`
	TSConfigPackages []string `json:"tsconfig_packages"`
}

var typesSteps = func() []TypesStep {
	var languages map[string]struct {
		Steps []TypesStep `json:"types_steps"`
	}
	if err := json.Unmarshal(languagesJSON, &languages); err != nil {
		panic("languages.json: " + err.Error())
	}
	var steps []TypesStep
	for _, language := range languages {
		steps = append(steps, language.Steps...)
	}
	slices.SortFunc(steps, func(a, b TypesStep) int { return strings.Compare(a.Package, b.Package) })
	return steps
}()

var bundleRules = func() map[string]bool {
	var languages map[string]struct {
		Rules []string `json:"bundle_rules"`
	}
	if err := json.Unmarshal(languagesJSON, &languages); err != nil {
		panic("languages.json: " + err.Error())
	}
	rules := make(map[string]bool)
	for _, language := range languages {
		for _, rule := range language.Rules {
			rules[rule] = true
		}
	}
	return rules
}()

const jsConfigName = "jsconfig.json"

var stepConfigExts = []string{".js", ".mjs", ".cjs", ".ts", ".mts", ".cts"}

type TypesProject struct {
	Dir    string
	Config string
	Step   TypesStep
}

func NearestTypesProject(c *config.Config, rel string) (TypesProject, bool, error) {
	dir, ok := NearestDir(c, rel, npmManifestFile)
	if !ok {
		return TypesProject{}, false, nil
	}
	manifest, err := readPackageJSON(c, path.Join(dir, npmManifestFile))
	if err != nil {
		return TypesProject{}, false, err
	}
	for _, step := range typesSteps {
		if !manifest.declares(step.Package) || !hasStepConfig(c, dir, step.Configs) {
			continue
		}
		if labels, _ := ExternalLabels(c, "npm", step.Package); len(labels) == 0 {
			continue
		}
		for _, name := range []string{tsConfigName, jsConfigName} {
			if IsFile(c, path.Join(dir, name)) {
				return TypesProject{Dir: dir, Config: name, Step: step}, true, nil
			}
		}
	}
	return TypesProject{}, false, nil
}

func hasStepConfig(c *config.Config, dir string, stems []string) bool {
	return slices.ContainsFunc(stems, func(stem string) bool {
		return slices.ContainsFunc(stepConfigExts, func(ext string) bool { return IsFile(c, path.Join(dir, stem+ext)) })
	})
}

func (p TypesProject) Covers(rel string) bool {
	sub := rel
	if p.Dir != "" {
		inside, ok := strings.CutPrefix(rel, p.Dir+"/")
		if !ok {
			return false
		}
		sub = inside
	}
	first, _, _ := strings.Cut(sub, "/")
	return first != "" && slices.Contains(p.Step.Sources, first)
}

func (p TypesProject) Writes(rel, name string) bool {
	return rel == p.Dir && slices.Contains(p.Step.Written, name)
}

func (p TypesProject) ConfigLabel(c *config.Config, from string) string {
	return label.New(c.RepoName, p.Dir, p.configName(c, from)).Rel(c.RepoName, from).String()
}

func (p TypesProject) configName(c *config.Config, rel string) string {
	for scope := range p.Step.Scopes {
		dir := path.Join(p.Dir, scope)
		if (rel == dir || strings.HasPrefix(rel, dir+"/")) && p.HasScope(c, scope) {
			return ScopeConfigName(scope)
		}
	}
	return "tsconfig"
}

func (p TypesProject) HasScope(c *config.Config, scope string) bool {
	dir := path.Join(p.Dir, scope)
	_, err := readDir(c, dir)
	return !errors.Is(err, fs.ErrNotExist) && !IsFile(c, path.Join(dir, tsConfigName))
}

func ScopeConfigName(scope string) string { return scope + "_tsconfig" }

func (p TypesProject) SourceDirs(c *config.Config, fail FailFunc) ([]string, error) {
	var roots []string
	for _, source := range p.Step.Sources {
		root := path.Join(p.Dir, source)
		if _, err := readDir(c, root); errors.Is(err, fs.ErrNotExist) {
			continue
		}
		roots = append(roots, root)
	}
	return sourceDirs(c, roots, fail)
}

func SourceDirsBelow(c *config.Config, rel string, fail FailFunc) ([]string, error) {
	var roots []string
	for _, folder := range Folders(c, rel) {
		roots = append(roots, path.Join(rel, folder))
	}
	return sourceDirs(c, roots, fail)
}

func sourceDirs(c *config.Config, roots []string, fail FailFunc) ([]string, error) {
	var dirs []string
	var walk func(rel string) error
	walk = func(rel string) error {
		name := path.Base(rel)
		if strings.HasPrefix(name, ".") || name == "node_modules" || Excluded(c, rel) || GitIgnored(c, rel, true, "typescript", fail) || IsFile(c, path.Join(rel, npmManifestFile)) {
			return nil
		}
		files, filesErr := TypesFiles(c, rel, fail)
		if filesErr != nil {
			return filesErr
		}
		if len(files) > 0 && !ignoresPackage(c, rel) {
			dirs = append(dirs, rel)
		}
		for _, folder := range Folders(c, rel) {
			if err := walk(path.Join(rel, folder)); err != nil {
				return err
			}
		}
		return nil
	}
	for _, root := range roots {
		if err := walk(root); err != nil {
			return nil, err
		}
	}
	slices.Sort(dirs)
	return dirs, nil
}

func ignoresPackage(c *config.Config, rel string) bool {
	if !HasBuildFile(c, rel) {
		return false
	}
	f := BuildFile(c, rel)
	return f != nil && slices.ContainsFunc(f.Directives, func(d rule.Directive) bool { return d.Key == "ignore" })
}

const BundleSourcesName = "bundle_sources"

func BundleDir(c *config.Config, rel string) (string, bool) {
	for dir := range Ancestors(rel) {
		if Cached(c, "bundle", dir, func() bool { return holdsBundleRule(BuildFile(c, dir)) }) {
			return dir, true
		}
		if IsFile(c, path.Join(dir, npmManifestFile)) {
			break
		}
	}
	return "", false
}

func holdsBundleRule(f *rule.File) bool {
	return f != nil && slices.ContainsFunc(f.Rules, func(r *rule.Rule) bool {
		return bundleRules[r.Kind()] && slices.Contains(r.AttrStrings("srcs"), ":"+BundleSourcesName)
	})
}

func TypesFiles(c *config.Config, rel string, fail FailFunc) ([]string, error) {
	entries, err := readDir(c, rel)
	if err != nil {
		return nil, fmt.Errorf("read %s: %w", rel, err)
	}
	var files []string
	for _, entry := range entries {
		name := entry.Name()
		file := path.Join(rel, name)
		if strings.HasPrefix(name, ".") || slices.Contains(c.ValidBuildFileNames, name) || IsLockFile(name) || !IsFile(c, file) || Excluded(c, file) || GitIgnored(c, file, false, "typescript", fail) {
			continue
		}
		files = append(files, name)
	}
	return files, nil
}

func NpmLabelFor(c *config.Config, dir, name string) (label.Label, bool) {
	labels, _ := ExternalLabels(c, "npm", name)
	for from := range Ancestors(dir) {
		if i := slices.IndexFunc(labels, func(l label.Label) bool { return l.Pkg == from }); i >= 0 {
			return labels[i], true
		}
	}
	return label.Label{}, false
}

func DeclaredNpmPackages(c *config.Config, dir string) ([]string, error) {
	manifest, err := readPackageJSON(c, path.Join(dir, npmManifestFile))
	if err != nil {
		return nil, err
	}
	names := slices.Collect(maps.Keys(manifest.Dependencies))
	names = slices.AppendSeq(names, maps.Keys(manifest.DevDependencies))
	slices.Sort(names)
	return slices.Compact(names), nil
}

func withoutGeneratedModules(c *config.Config, rel string, refs []ImportRef) []ImportRef {
	generated := func(ref ImportRef) bool {
		return ref.Relative && slices.ContainsFunc(typesSteps, func(step TypesStep) bool { return slices.Contains(step.Modules, path.Base(ref.Root)) })
	}
	if !slices.ContainsFunc(refs, generated) {
		return refs
	}
	project, ok, err := NearestTypesProject(c, rel)
	if err != nil || !ok {
		return refs
	}
	return slices.DeleteFunc(refs, func(ref ImportRef) bool {
		return ref.Relative && slices.Contains(project.Step.Modules, path.Base(ref.Root))
	})
}
