package common

import (
	"encoding/json"
	"errors"
	"fmt"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

var npmManifestFile = ManifestName("npm")

func OwningPackageJSON(c *config.Config, pkg string) string {
	dir, ok := NearestDir(c, pkg, npmManifestFile)
	if !ok {
		return ""
	}
	return path.Join(dir, npmManifestFile)
}

func NpmMissingHint(c *config.Config, pkg, name string) string {
	if name == editorModule {
		name = typesPackage(editorModule)
	}
	owner := OwningPackageJSON(c, pkg)
	if owner == "" {
		owner = npmManifestFile
	}
	if isSubpathImport(name) {
		if manifest, err := readPackageJSON(c, owner); err == nil && len(manifest.importTargets(name)) > 0 {
			return owner + " has an \"imports\" entry for this import, but it leads to no source file"
		}
		return "add an \"imports\" entry for \"" + name + "\" to " + owner
	}
	if manifest, err := readPackageJSON(c, owner); err == nil && manifest.Name != "" && manifest.Name == NpmPackageName(name) {
		return owner + " has this name, but no \"exports\" entry that leads to a source file for this import"
	}
	if hint := aliasWithoutFile(c, name); hint != "" {
		return hint
	}
	return tsPathsFor(c).missingHint() + "add \"" + NpmPackageName(name) + "\" to " + owner + " dependencies"
}

func aliasWithoutFile(c *config.Config, spec string) string {
	paths := tsPathsFor(c)
	if paths == nil {
		return ""
	}
	targets, catchAll := paths.pathsTargets(spec)
	if len(targets) == 0 || catchAll || slices.ContainsFunc(targets, func(target string) bool { return namesModuleFile(c, target) }) {
		return ""
	}
	return paths.Config + " \"paths\" maps this import to " + strings.Join(targets, " and ") + ", but no file is there"
}

func namesModuleFile(c *config.Config, target string) bool {
	root := aliasRef(target, JSModuleExts).root
	if IsFile(c, target) {
		return true
	}
	for _, name := range ModuleNames(root) {
		for _, ext := range slices.Concat(JSModuleExts, declarationSuffixes) {
			if IsFile(c, name+ext) {
				return true
			}
		}
	}
	return false
}

type packageJSON struct {
	Name            string                     `json:"name"`
	Exports         json.RawMessage            `json:"exports"`
	Browser         json.RawMessage            `json:"browser"`
	Imports         json.RawMessage            `json:"imports"`
	Type            string                     `json:"type"`
	Dependencies    map[string]json.RawMessage `json:"dependencies"`
	DevDependencies map[string]json.RawMessage `json:"devDependencies"`
	Workspaces      workspaceGlobs             `json:"workspaces"`
	Bin             packageBins                `json:"bin"`
	err             error
}

type workspaceGlobs []string

func (w *workspaceGlobs) UnmarshalJSON(data []byte) error {
	var list []string
	if json.Unmarshal(data, &list) == nil {
		*w = list
		return nil
	}
	var obj struct {
		Packages []string `json:"packages"`
	}
	if json.Unmarshal(data, &obj) != nil {
		return errors.New(`"workspaces" is neither a list of globs nor an object with a "packages" list`)
	}
	*w = obj.Packages
	return nil
}

func readPackageJSON(c *config.Config, rel string) (packageJSON, error) {
	pkg := Cached(c, "package.json", rel, func() (pkg packageJSON) {
		pkg.err = ReadManifest(c.RepoRoot, rel, func(content []byte) error { return json.Unmarshal(content, &pkg) })
		return pkg
	})
	return pkg, pkg.err
}

func IsESMPackage(c *config.Config, pkg string) (bool, error) {
	owner := OwningPackageJSON(c, pkg)
	if owner == "" {
		return false, nil
	}
	p, err := readPackageJSON(c, owner)
	return err == nil && p.Type == "module", err
}

func RootDeclares(c *config.Config, names ...string) (bool, error) {
	p, err := readPackageJSON(c, npmManifestFile)
	if err != nil {
		return false, err
	}
	for _, name := range names {
		if !p.declares(name) {
			return false, nil
		}
	}
	return true, nil
}

var JestConfigs = []string{"jest.config.js", "jest.config.mjs", "jest.config.cjs", "jest.config.json"}

func JestConfig(c *config.Config, pkg string) string {
	for _, name := range JestConfigs {
		if IsFile(c, path.Join(pkg, name)) {
			return name
		}
	}
	return ""
}

func inheritedJestConfig(args language.GenerateArgs) (string, error) {
	if own := JestConfig(args.Config, args.Rel); own != "" {
		return own, nil
	}
	top, _, _, err := nearestDeclaring(args.Config, args.Rel, jestRunner, "jest-cli")
	if err != nil {
		return "", err
	}
	for dir := range Ancestors(args.Rel) {
		if file := moduleNamed(args.Config, dir, jestStem); file != "" {
			return configLibrary(args, dir, file, jestStem), nil
		}
		if dir == top {
			break
		}
	}
	return "", nil
}

const (
	RootNodeModules = "//:node_modules"
	RootPackageJSON = "//:" + PackageJSONName
	RootTSConfig    = "//:tsconfig"
)

type JestSetup struct {
	esm    bool
	config string
}

func isInheritedJestConfig(args language.GenerateArgs, r *rule.Rule, value string) bool {
	if IsVitest(r) || args.Config == nil {
		return false
	}
	if strings.HasSuffix(value, ":"+strings.ReplaceAll(jestStem, ".", "_")) {
		return true
	}
	config, err := inheritedJestConfig(args)
	return err == nil && config == value
}

func NewJestSetup(args language.GenerateArgs) (*JestSetup, error) {
	c, pkg := args.Config, args.Rel
	declared, err := RootDeclares(c, "jest-cli", "jest-junit")
	if err != nil {
		return nil, err
	}
	if !declared {
		return nil, errors.New(`add "jest-cli" and "jest-junit" to devDependencies in ` + npmManifestFile)
	}
	esm, err := IsESMPackage(c, pkg)
	if err != nil {
		return nil, err
	}
	config, err := inheritedJestConfig(args)
	if err != nil {
		return nil, err
	}
	return &JestSetup{esm: esm, config: config}, nil
}

func (s *JestSetup) Apply(r *rule.Rule) {
	if s.esm {
		r.SetAttr("node_options", []string{"--experimental-vm-modules"})
	}
	if s.config != "" {
		r.SetAttr("config", s.config)
	}
}

func NearestTSConfig(c *config.Config, rel string) string {
	dir, ok := NearestDir(c, rel, tsConfigName)
	name := "tsconfig"
	if project, found, err := NearestTypesProject(c, rel); err == nil && found && (!ok || len(project.Dir) >= len(dir)) {
		dir, ok, name = project.Dir, true, project.configName(c, rel)
	}
	switch {
	case !ok:
		return ""
	case dir == "" && name == "tsconfig":
		return RootTSConfig
	case dir == rel:
		return ":" + name
	}
	return "//" + dir + ":" + name
}

func TSConfigDeps(c *config.Config, rel string) ([]string, error) {
	return TSConfigDepsOf(c, rel, tsConfigName)
}

func TSConfigDepsOf(c *config.Config, rel, name string) ([]string, error) {
	var out []string
	file := filepath.Join(c.RepoRoot, filepath.FromSlash(rel), name)
	doc, err := readTSConfig(c, file)
	if err != nil {
		return nil, err
	}
	start, solution := file, ""
	if doc.source != "" {
		start, solution = filepath.Join(filepath.Dir(file), doc.source), file
	}
	err = addTSConfigParents(c, rel, start, solution, map[string]bool{start: true}, &out)
	if err != nil {
		return nil, err
	}
	for _, name := range slices.Concat(tsPathsFor(c).typeNames(), AmbientTSTypes(c)) {
		for _, pkg := range []string{typesPackage(name), name} {
			labels, _ := ExternalLabels(c, "npm", pkg)
			for _, l := range labels {
				if dep := l.Rel(c.RepoName, rel).String(); !slices.Contains(out, dep) {
					out = append(out, dep)
				}
			}
		}
	}
	return out, nil
}

func addTSConfigParents(c *config.Config, rel, file, solution string, seen map[string]bool, out *[]string) error {
	doc, err := readTSConfig(c, file)
	if err != nil {
		return err
	}
	add := func(l label.Label) {
		if name := l.Rel(c.RepoName, rel).String(); !slices.Contains(*out, name) {
			*out = append(*out, name)
		}
	}
	for _, ext := range doc.extends {
		base, ok := pathExtendsBase(filepath.Dir(file), ext)
		if !ok {
			packages, _ := ExternalLabels(c, "npm", ext)
			for _, l := range packages {
				add(l)
			}
			continue
		}
		abs, ok, readErr := existingConfigFile(base)
		if readErr != nil {
			return fmt.Errorf("extends %q: %w", ext, readErr)
		}
		if !ok {
			continue
		}
		ignored, ignoreErr := gitIgnoredConfig(c, abs)
		if ignoreErr != nil {
			return ignoreErr
		}
		if ignored {
			continue
		}
		parent, ok := workspaceRel(c.RepoRoot, abs)
		if !ok || seen[abs] {
			continue
		}
		seen[abs] = true
		if path.Base(parent) == tsConfigName && abs != solution {
			add(label.New("", packageDir(parent), "tsconfig"))
			continue
		}
		add(label.New("", packageDir(parent), path.Base(parent)))
		if parentErr := addTSConfigParents(c, rel, abs, solution, seen, out); parentErr != nil {
			return parentErr
		}
	}
	return nil
}
