package common

import (
	"cmp"
	"encoding/json"
	"errors"
	"fmt"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/tailscale/hujson"
)

const (
	tsConfigName = "tsconfig.json"
	tsPathsKey   = "_dx_tsconfig"

	astroClientTypes = "astro/client"
)

type TSPaths struct {
	Config  string
	baseURL string
	hasBase bool
	exact   map[string][]string
	wild    []tsPattern
	missing []string
	types   []string
	astro   bool
}

type tsPattern struct {
	prefix, suffix string
	targets        []string
}

type tsState struct {
	rel   string
	paths *TSPaths
}

func ConfigureTSPaths(c *config.Config, rel string) error {
	var inherited *TSPaths
	if st, ok := c.Exts[tsPathsKey].(*tsState); ok && st != nil {
		if st.rel == rel {
			return nil
		}
		inherited = st.paths
	}
	paths, found, err := LoadTSPaths(c, rel)
	if err != nil || !found {
		c.Exts[tsPathsKey] = &tsState{rel: rel, paths: inherited}
		return err
	}
	c.Exts[tsPathsKey] = &tsState{rel: rel, paths: paths}
	return nil
}

func tsPathsFor(c *config.Config) *TSPaths {
	if c == nil {
		return nil
	}
	if st, ok := c.Exts[tsPathsKey].(*tsState); ok && st != nil {
		return st.paths
	}
	return nil
}

type tsRawOptions struct {
	hasBase  bool
	base     string
	baseDir  string
	hasPaths bool
	paths    map[string][]string
	pathsDir string
	missing  []string
	modes    tsModes
	types    []string
	astro    bool
}

type tsModes struct {
	isolatedDeclarations *bool
	jsx                  *string
	jsxImportSource      *string
	importHelpers        *bool
}

type TSModes struct {
	IsolatedDeclarations bool
	PreserveJSX          bool
	ImportsJSXRuntime    bool
	JSXImportSource      string
	ImportsHelpers       bool
}

const defaultJSXImportSource = "react"

func NearestTSModes(c *config.Config, rel string) (TSModes, error) {
	dir, ok := NearestDir(c, rel, tsConfigName)
	if !ok {
		return TSModes{}, nil
	}
	raw, err := loadTSConfig(c, filepath.Join(c.RepoRoot, filepath.FromSlash(dir), tsConfigName), map[string]bool{})
	if err != nil {
		return TSModes{}, tsConfigError("//"+path.Join(dir, tsConfigName), err)
	}
	isolated, modes := raw.modes.isolatedDeclarations, TSModes{JSXImportSource: defaultJSXImportSource}
	modes.IsolatedDeclarations = isolated != nil && *isolated
	if jsx := raw.modes.jsx; jsx != nil {
		modes.PreserveJSX = strings.EqualFold(*jsx, "preserve")
		modes.ImportsJSXRuntime = modes.PreserveJSX || strings.EqualFold(*jsx, "react-jsx") || strings.EqualFold(*jsx, "react-jsxdev")
	}
	if helpers := raw.modes.importHelpers; helpers != nil {
		modes.ImportsHelpers = *helpers
	}
	if source := raw.modes.jsxImportSource; source != nil {
		modes.JSXImportSource = *source
	}
	return modes, nil
}

func (o *tsRawOptions) merge(from tsRawOptions) {
	if from.hasBase {
		o.hasBase, o.base, o.baseDir = true, from.base, from.baseDir
	}
	if from.hasPaths {
		o.hasPaths, o.paths, o.pathsDir, o.missing = true, from.paths, from.pathsDir, nil
	}
	o.missing = append(o.missing, from.missing...)
	if from.types != nil {
		o.types = from.types
	}
	o.astro = o.astro || from.astro
	o.modes.isolatedDeclarations = cmp.Or(from.modes.isolatedDeclarations, o.modes.isolatedDeclarations)
	o.modes.jsx = cmp.Or(from.modes.jsx, o.modes.jsx)
	o.modes.importHelpers = cmp.Or(from.modes.importHelpers, o.modes.importHelpers)
	o.modes.jsxImportSource = cmp.Or(from.modes.jsxImportSource, o.modes.jsxImportSource)
}

func LoadTSPaths(c *config.Config, rel string) (*TSPaths, bool, error) {
	dir := filepath.Join(c.RepoRoot, filepath.FromSlash(rel))
	var file string
	for _, name := range []string{tsConfigName, "jsconfig.json"} {
		if IsFile(c, path.Join(rel, name)) {
			file = filepath.Join(dir, name)
			break
		}
	}
	if file == "" {
		return nil, false, nil
	}
	display := "//" + path.Join(rel, filepath.Base(file))
	raw, err := loadTSConfig(c, file, map[string]bool{})
	if err != nil {
		return nil, true, tsConfigError(display, err)
	}
	paths := buildTSPaths(c.RepoRoot, dir, raw, display)
	project, ok, err := NearestTypesProject(c, rel)
	if err != nil {
		return nil, true, err
	}
	if ok && project.Dir == rel {
		if aliasErr := paths.addAliases(c.RepoRoot, project); aliasErr != nil {
			return nil, true, tsConfigError(display, aliasErr)
		}
	}
	return paths, true, nil
}

func tsConfigError(display string, err error) error {
	if strings.HasPrefix(err.Error(), display+": ") {
		return fmt.Errorf("tsconfig: %w", err)
	}
	return fmt.Errorf("tsconfig: %s: %w", display, err)
}

type tsConfigFile struct {
	extends []string
	baseURL *string
	paths   map[string][]string
	modes   tsModes
	types   []string
	astro   bool
	include []string
	files   []string
	exclude []string
	source  string

	references []tsReference
}

func TSConfigSource(c *config.Config, rel string) (string, error) {
	doc, err := readTSConfig(c, filepath.Join(c.RepoRoot, filepath.FromSlash(rel), tsConfigName))
	if err != nil {
		return "", err
	}
	return cmp.Or(doc.source, tsConfigName), nil
}

func solutionSource(dir string, references []tsReference) string {
	for _, reference := range references {
		name := path.Clean(reference.Path)
		if name == tsConfigName || strings.Contains(name, "/") {
			continue
		}
		if info, err := os.Stat(filepath.Join(dir, name)); err == nil && info.Mode().IsRegular() {
			return name
		}
	}
	return ""
}

type tsReference struct {
	Path string `json:"path"`
}

func readTSConfig(c *config.Config, file string) (tsConfigFile, error) {
	type result struct {
		config tsConfigFile
		err    error
	}
	r := Cached(c, "tsconfig", file, func() result {
		parsed, err := parseTSConfig(c.RepoRoot, file)
		return result{parsed, err}
	})
	return r.config, r.err
}

func parseTSConfig(repoRoot, file string) (tsConfigFile, error) {
	data, err := ReadSource(file)
	if err != nil {
		return tsConfigFile{}, err
	}
	var doc struct {
		Extends         json.RawMessage `json:"extends"`
		Include         []string        `json:"include"`
		Files           []string        `json:"files"`
		Exclude         []string        `json:"exclude"`
		References      []tsReference   `json:"references"`
		CompilerOptions struct {
			BaseURL              *string             `json:"baseUrl"`
			Paths                map[string][]string `json:"paths"`
			IsolatedDeclarations *bool               `json:"isolatedDeclarations"`
			JSX                  *string             `json:"jsx"`
			JSXImportSource      *string             `json:"jsxImportSource"`
			ImportHelpers        *bool               `json:"importHelpers"`
			Types                []string            `json:"types"`
		} `json:"compilerOptions"`
	}
	if unmarshalErr := UnmarshalJSONC(data, &doc); unmarshalErr != nil {
		return tsConfigFile{}, fmt.Errorf("%s: %v", relDisplay(repoRoot, file), unmarshalErr)
	}
	options := doc.CompilerOptions
	out := tsConfigFile{baseURL: options.BaseURL, paths: options.Paths, modes: tsModes{options.IsolatedDeclarations, options.JSX, options.JSXImportSource, options.ImportHelpers}, types: options.Types, include: doc.Include, files: doc.Files, exclude: doc.Exclude, references: doc.References}
	if len(doc.Extends) > 0 && string(doc.Extends) != "null" {
		var one string
		if unmarshalErr := json.Unmarshal(doc.Extends, &one); unmarshalErr == nil {
			out.extends = []string{one}
		} else if listErr := json.Unmarshal(doc.Extends, &out.extends); listErr != nil {
			return tsConfigFile{}, fmt.Errorf("%s: extends must be a string or an array of strings", relDisplay(repoRoot, file))
		}
	}
	if doc.Files != nil && len(doc.Files) == 0 && doc.Include == nil && len(out.extends) == 0 {
		if source := solutionSource(filepath.Dir(file), doc.References); source != "" {
			out.source, out.extends, out.files = source, []string{"./" + source}, nil
		}
	}
	out.astro = slices.ContainsFunc(out.extends, func(ext string) bool { return strings.HasPrefix(ext, "astro/tsconfigs/") }) ||
		slices.ContainsFunc(slices.Concat(doc.Include, doc.Files), func(entry string) bool {
			return slices.Contains(strings.Split(entry, "/"), ".astro")
		})
	return out, nil
}

func loadTSConfig(c *config.Config, file string, stack map[string]bool) (tsRawOptions, error) {
	repoRoot := c.RepoRoot
	doc, err := readTSConfig(c, file)
	if err != nil {
		return tsRawOptions{}, err
	}
	dir := filepath.Dir(file)
	extends := doc.extends
	if doc.source != "" && len(stack) > 0 {
		extends = nil
	} else if stack[file] {
		return tsRawOptions{}, fmt.Errorf("extends cycle through %s", relDisplay(repoRoot, file))
	}
	stack[file] = true
	defer delete(stack, file)
	var out tsRawOptions
	for _, ext := range extends {
		if generated, ok, ignoreErr := ungeneratedConfig(c, dir, ext); ignoreErr != nil {
			return tsRawOptions{}, fmt.Errorf("%s: extends %q: %v", relDisplay(repoRoot, file), ext, ignoreErr)
		} else if ok {
			out.merge(generated)
			continue
		}
		parent, ok, resolveErr := resolveExtends(repoRoot, dir, ext)
		if resolveErr != nil {
			return tsRawOptions{}, fmt.Errorf("%s: %v", relDisplay(repoRoot, file), resolveErr)
		}
		if !ok {
			if parent, ok, resolveErr = workspaceExtends(c, dir, ext); resolveErr != nil {
				return tsRawOptions{}, fmt.Errorf("%s: extends %q: %w", relDisplay(repoRoot, file), ext, resolveErr)
			}
		}
		if !ok {
			NoteSkipped("tsconfig", fmt.Sprintf("extends %q in %s", ext, relDisplay(repoRoot, file)),
				fmt.Errorf("its options are not read because package %s is not installed; run pnpm install", NpmPackageName(ext)))
			continue
		}
		opts, resolveErr := loadTSConfig(c, parent, stack)
		if resolveErr != nil {
			return tsRawOptions{}, resolveErr
		}
		out.merge(opts)
	}
	own := tsRawOptions{modes: doc.modes, types: doc.types, astro: doc.astro}
	if doc.baseURL != nil {
		own.hasBase, own.base, own.baseDir = true, *doc.baseURL, dir
	}
	if doc.paths != nil {
		own.hasPaths, own.paths, own.pathsDir = true, doc.paths, dir
	}
	out.merge(own)
	return out, nil
}

func ungeneratedConfig(c *config.Config, dir, ext string) (tsRawOptions, bool, error) {
	base, ok := pathExtendsBase(dir, ext)
	if !ok {
		return tsRawOptions{}, false, nil
	}
	if _, exists, err := existingConfigFile(base); err != nil || exists {
		return tsRawOptions{}, false, err
	}
	file := strings.TrimSuffix(base, ".json") + ".json"
	ignored, err := gitIgnoredConfig(c, file)
	if err != nil || !ignored {
		return tsRawOptions{}, false, err
	}
	out := tsRawOptions{missing: []string{relDisplay(c.RepoRoot, file)}}
	configDir, name := filepath.Split(file)
	if filepath.Base(configDir) == ".svelte-kit" && name == tsConfigName {
		out.hasPaths, out.pathsDir = true, configDir
		out.paths = map[string][]string{"$lib": {"../src/lib"}, "$lib/*": {"../src/lib/*"}}
	}
	return out, true, nil
}

func gitIgnoredConfig(c *config.Config, file string) (bool, error) {
	rel, ok := workspaceRel(c.RepoRoot, file)
	if !ok {
		return false, nil
	}
	var refused error
	ignored := GitIgnored(c, rel, false, "tsconfig", func(_ PackageRef, format string, args ...any) {
		refused = fmt.Errorf(format, args...)
	})
	return ignored, refused
}

func resolveExtends(repoRoot, dir, ext string) (string, bool, error) {
	if ext == "" {
		return "", false, errors.New("empty extends entry")
	}
	if base, ok := pathExtendsBase(dir, ext); ok {
		if file, fileOK, err := existingConfigFile(base); err != nil || fileOK {
			return file, fileOK, err
		}
		return "", false, fmt.Errorf("extends %q: file not found", ext)
	}
	root := filepath.Clean(repoRoot)
	for d := dir; ; d = filepath.Dir(d) {
		if file, ok, err := existingConfigFile(filepath.Join(d, "node_modules", filepath.FromSlash(ext))); err != nil || ok {
			return file, ok, err
		}
		if d == root || filepath.Dir(d) == d || !strings.HasPrefix(d, root) {
			break
		}
	}
	return "", false, nil
}

func pathExtendsBase(dir, ext string) (string, bool) {
	if rooted(ext) {
		return ext, true
	}
	if strings.HasPrefix(ext, "./") || strings.HasPrefix(ext, "../") || ext == "." || ext == ".." {
		return filepath.Join(dir, filepath.FromSlash(ext)), true
	}
	return "", false
}

func rooted(p string) bool { return filepath.IsAbs(p) || strings.HasPrefix(p, "/") }

func existingConfigFile(base string) (string, bool, error) {
	candidates := []string{base}
	if !strings.HasSuffix(base, ".json") {
		candidates = append(candidates, base+".json")
	}
	for _, file := range append(candidates, filepath.Join(base, tsConfigName)) {
		exists, dir, err := statKind(file)
		if err != nil {
			return "", false, fmt.Errorf("could not read %s: %w", filepath.Base(file), pathCause(err))
		}
		if exists && !dir {
			return file, true, nil
		}
	}
	return "", false, nil
}

func relDisplay(repoRoot, file string) string {
	if r, ok := workspaceRel(repoRoot, file); ok {
		return "//" + r
	}
	return file
}

func workspaceRel(repoRoot, abs string) (string, bool) {
	r, err := filepath.Rel(filepath.Clean(repoRoot), filepath.Clean(abs))
	if err != nil {
		return "", false
	}
	r = filepath.ToSlash(r)
	if r == ".." || strings.HasPrefix(r, "../") {
		return "", false
	}
	if r == "." {
		r = ""
	}
	return r, true
}

func (t *TSPaths) addAliases(repoRoot string, project TypesProject) error {
	for _, alias := range slices.Sorted(maps.Keys(project.Step.Aliases)) {
		for _, folder := range project.Step.Aliases[alias] {
			target := path.Join(project.Dir, folder)
			exists, isDir, err := statKind(filepath.Join(repoRoot, filepath.FromSlash(target)))
			if err != nil {
				return fmt.Errorf("could not read %s: %w", folder, pathCause(err))
			}
			if !exists || !isDir {
				continue
			}
			if _, declared := t.exact[alias]; !declared && target != "" {
				t.exact[alias] = []string{target}
			}
			if !slices.ContainsFunc(t.wild, func(p tsPattern) bool { return p.prefix == alias+"/" && p.suffix == "" }) {
				t.wild = append(t.wild, tsPattern{prefix: alias + "/", targets: []string{path.Join(target, "*")}})
			}
			break
		}
	}
	return nil
}

func resolveTSPath(repoRoot, dir, leafDir, p string) (string, bool) {
	return workspaceRel(repoRoot, resolveAbs(dir, leafDir, p))
}

func buildTSPaths(repoRoot, leafDir string, raw tsRawOptions, display string) *TSPaths {
	out := &TSPaths{Config: strings.TrimPrefix(display, "//"), exact: map[string][]string{}, missing: raw.missing, types: raw.types, astro: raw.astro}
	pathsDir := raw.pathsDir
	if raw.hasBase {
		if base, ok := resolveTSPath(repoRoot, raw.baseDir, leafDir, raw.base); ok {
			out.baseURL, out.hasBase = base, true
		}
		pathsDir = resolveAbs(raw.baseDir, leafDir, raw.base)
	}
	if !raw.hasPaths {
		return out
	}
	for _, key := range slices.Sorted(maps.Keys(raw.paths)) {
		var targets []string
		for _, t := range raw.paths[key] {
			if r, ok := resolveTSPath(repoRoot, pathsDir, leafDir, t); ok {
				targets = append(targets, r)
			}
		}
		if len(targets) == 0 {
			continue
		}
		switch strings.Count(key, "*") {
		case 0:
			out.exact[key] = targets
		case 1:
			i := strings.Index(key, "*")
			out.wild = append(out.wild, tsPattern{prefix: key[:i], suffix: key[i+1:], targets: targets})
		}
	}
	return out
}

func resolveAbs(dir, leafDir, p string) string {
	if rest, ok := strings.CutPrefix(p, "${configDir}"); ok {
		return filepath.Clean(leafDir + rest)
	}
	if rooted(p) {
		return filepath.Clean(p)
	}
	return filepath.Join(dir, filepath.FromSlash(p))
}

func (t *TSPaths) Candidates(spec string) []string {
	if t == nil || spec == "" {
		return nil
	}
	raw, _ := t.pathsTargets(spec)
	if t.hasBase {
		raw = append(raw, path.Join(t.baseURL, spec))
	}
	seen := map[string]bool{}
	var out []string
	for _, r := range raw {
		r = path.Clean(r)
		if r == "." || r == ".." || strings.HasPrefix(r, "../") || strings.HasPrefix(r, "/") || seen[r] {
			continue
		}
		seen[r] = true
		out = append(out, r)
	}
	return out
}

func (t *TSPaths) pathsTargets(spec string) (targets []string, catchAll bool) {
	if exact, ok := t.exact[spec]; ok {
		return slices.Clone(exact), false
	}
	best := -1
	for i, p := range t.wild {
		if len(spec) < len(p.prefix)+len(p.suffix) || !strings.HasPrefix(spec, p.prefix) || !strings.HasSuffix(spec, p.suffix) {
			continue
		}
		if best < 0 || len(p.prefix) > len(t.wild[best].prefix) {
			best = i
		}
	}
	if best < 0 {
		return nil, false
	}
	p := t.wild[best]
	star := spec[len(p.prefix) : len(spec)-len(p.suffix)]
	for _, target := range p.targets {
		targets = append(targets, strings.Replace(target, "*", star, 1))
	}
	return targets, p.prefix == "" && p.suffix == ""
}

func (t *TSPaths) typeNames() []string {
	if t == nil {
		return nil
	}
	return t.types
}

func AmbientTSTypes(c *config.Config) []string {
	t := tsPathsFor(c)
	if t == nil || !t.astro || slices.Contains(t.types, astroClientTypes) {
		return nil
	}
	if labels, _ := ExternalLabels(c, "npm", astroClientTypes); len(labels) == 0 {
		return nil
	}
	return append(slices.Clone(t.types), astroClientTypes)
}

func (t *TSPaths) missingHint() string {
	if t == nil || len(t.missing) == 0 {
		return ""
	}
	return "generate " + strings.Join(t.missing, " and ") + ", which is missing and can define this import; "
}

func UnmarshalJSONC(data []byte, v any) error {
	std, err := hujson.Standardize(data)
	if err != nil {
		return err
	}
	return json.Unmarshal(std, v)
}

func TSTypeNames(c *config.Config) []string {
	return tsPathsFor(c).typeNames()
}
