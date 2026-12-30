package rust

import (
	_ "embed"
	"encoding/json"
	"fmt"
	"maps"
	"path"
	"slices"
	"sort"
	"strconv"
	"strings"
	"sync"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	exampleKind = "example"
	benchKind   = "bench"
)

var (
	cargoMainRoots = map[string]string{libraryKind: "src/lib.rs", binaryKind: "src/main.rs"}
	cargoRootDirs  = map[string]string{binaryKind: "src/bin", testKind: "tests", exampleKind: "examples", benchKind: "benches"}
	cargoSuffixes  = map[string]string{exampleKind: "_example", benchKind: "_bench"}
)

type cargoTarget struct {
	kind             string
	name             string
	logical          string
	crateName        string
	path             string
	harness          bool
	exampleTest      bool
	requiredFeatures []string
	missingFeatures  []string
	crateTypes       []string
	otherCrateTypes  []string
	procMacro        bool
	flavor           string
	discovered       bool
	excluded         bool
}

func (t *cargoTarget) setName(name string) error {
	normalized, err := common.Normalize(name)
	if err != nil {
		return err
	}
	crate, err := CrateName(name)
	if err != nil {
		return err
	}
	t.logical = name
	t.crateName = crate
	t.name = normalized + cargoSuffixes[t.kind]
	return nil
}

func (t cargoTarget) skipped() bool { return t.excluded || len(t.missingFeatures) > 0 }

func (t cargoTarget) crate() string {
	if t.crateName != "" {
		return t.crateName
	}
	return t.name
}

func (m *cargoManifest) defaults() crateDefaults {
	return crateDefaults{edition: m.edition, features: m.defaultCfgs, testFeatures: m.testCfgs, version: m.version, description: m.description}
}

func (m *cargoManifest) libCrateName() string {
	for _, t := range m.targets {
		if t.kind == libraryKind {
			return t.crate()
		}
	}
	name, err := CrateName(m.packageName)
	if err != nil {
		return ""
	}
	return name
}

type cargoManifest struct {
	packageName    string
	edition        string
	version        string
	description    string
	targets        []cargoTarget
	auto           map[string]*bool
	normalDeps     map[string]cargoDependency
	devDeps        map[string]cargoDependency
	buildDeps      map[string]cargoDependency
	virtual        bool
	workspaceRoot  bool
	workspaceDeps  map[string]cargoDependency
	build          *cargoBuild
	features       map[string]bool
	defaultCfgs    []string
	testCfgs       []string
	selfDevCfgs    []string
	featureTable   map[string][]string
	builtDeps      []featureDep
	devFeatureDeps []featureDep
	devVariant     bool
	pathDeps       []featureDep
	sharedDeps     []featureDep
	optionalDeps   map[string]bool

	declaresEdition  bool
	inheritVersion   bool
	inheritEdition   bool
	inheritDesc      bool
	workspacePath    string
	workspaceVersion string
	workspaceEdition string
	workspaceDesc    string
	workspaceMembers []string
	workspaceExclude []string

	// outsidePathDep says that a path dependency is in another Cargo workspace. all_crate_deps lists it as a crate.
	outsidePathDep bool
}

type cargoBuild struct {
	path     string
	disabled bool
}

type cargoRoot struct {
	name string
	path string
}

func (m *cargoManifest) roots(kind string, files map[string]bool, packagePath string) []cargoRoot {
	var roots []cargoRoot
	if main := cargoMainRoots[kind]; main != "" && files[path.Join(packagePath, main)] {
		roots = append(roots, cargoRoot{name: m.packageName, path: main})
	}
	if dir := cargoRootDirs[kind]; dir != "" {
		roots = append(roots, rootsIn(packagePath, dir, slices.Collect(maps.Keys(files)))...)
	}
	return roots
}

func rootsIn(packagePath, dir string, files []string) []cargoRoot {
	var roots []cargoRoot
	prefix := path.Join(packagePath, dir) + "/"
	for _, file := range files {
		rel, ok := strings.CutPrefix(file, prefix)
		if !ok || strings.HasPrefix(rel, ".") {
			continue
		}
		name, ok := strings.CutSuffix(rel, "/main.rs")
		if !ok {
			name, ok = strings.CutSuffix(rel, ".rs")
		}
		if ok && !strings.Contains(name, "/") {
			roots = append(roots, cargoRoot{name: name, path: path.Join(dir, rel)})
		}
	}
	slices.SortFunc(roots, func(a, b cargoRoot) int { return strings.Compare(a.path, b.path) })
	return roots
}

func (m *cargoManifest) resolvePaths(exists func(string) bool) {
	for i := range m.targets {
		target := &m.targets[i]
		if target.path != "" {
			continue
		}
		var candidates []string
		if dir := cargoRootDirs[target.kind]; dir != "" {
			candidates = []string{path.Join(dir, target.logical+".rs"), path.Join(dir, target.logical, "main.rs")}
		}
		if main := cargoMainRoots[target.kind]; target.logical == m.packageName && main != "" {
			candidates = slices.Insert(candidates, 0, main)
		} else if main != "" {
			candidates = append(candidates, main)
		}
		target.path = candidates[max(slices.IndexFunc(candidates, exists), 0)]
	}
}

func (m *cargoManifest) discovers(kind string) bool {
	declared := slices.ContainsFunc(m.targets, func(t cargoTarget) bool { return t.kind == kind })
	if kind == libraryKind && declared {
		return false
	}
	if auto := m.auto[kind]; auto != nil {
		return *auto
	}
	return m.edition != "2015" || !declared
}

func (m *cargoManifest) withImplicitTargets(files map[string]bool, packagePath string, excluded func(string) bool) error {
	paths := make(map[string]bool)
	names := make(map[string]bool)
	for _, target := range m.targets {
		paths[target.path] = true
		names[target.kind+":"+target.logical] = true
	}
	var implicit []cargoTarget
	for _, kind := range []string{libraryKind, binaryKind, testKind, exampleKind} {
		if !m.discovers(kind) {
			continue
		}
		for _, root := range m.roots(kind, files, packagePath) {
			if paths[root.path] || names[kind+":"+root.name] {
				continue
			}
			target := cargoTarget{kind: kind, path: root.path, harness: true, discovered: true}
			if err := target.setName(root.name); err != nil {
				return fmt.Errorf("the Cargo target root %s: %w", path.Join(packagePath, root.path), err)
			}
			if kind == testKind {
				target.name = IntegrationTestName(target.name)
				target.crateName = target.name
			}
			implicit = append(implicit, target)
		}
	}
	m.targets = append(m.targets, implicit...)
	for i := range m.targets {
		m.targets[i].excluded = excluded(path.Join(packagePath, m.targets[i].path))
	}
	if script := path.Join(packagePath, "build.rs"); m.build == nil && (files[script] || excluded(script)) {
		m.build = &cargoBuild{path: "build.rs"}
	}
	m.disambiguateLibBin()
	return m.validateTargetClaims()
}

func (m *cargoManifest) disambiguateLibBin() {
	bins := make(map[string]bool)
	for _, target := range m.targets {
		if !target.skipped() && (target.kind == binaryKind || target.kind == exampleKind || target.kind == benchKind) {
			bins[target.name] = true
		}
	}
	for i := range m.targets {
		target := &m.targets[i]
		if target.kind != libraryKind {
			continue
		}
		for bins[target.name] {
			if target.crateName == "" {
				target.crateName = target.name
			}
			target.name += "_lib"
		}
	}
}

func (m *cargoManifest) declaresFeature(feature string) bool {
	dep, _, ofDep := strings.Cut(feature, "/")
	if !ofDep {
		return m.features[feature]
	}
	crate, err := CrateName(dep)
	return err == nil && slices.ContainsFunc([]map[string]cargoDependency{m.normalDeps, m.devDeps, m.buildDeps}, func(deps map[string]cargoDependency) bool {
		_, ok := deps[crate]
		return ok
	})
}

func (m *cargoManifest) validateTargetClaims() error {
	seenNames := make(map[string]string)
	seenPaths := make(map[string]string)
	for _, target := range m.targets {
		if target.excluded {
			continue
		}
		for _, feature := range target.requiredFeatures {
			if !m.declaresFeature(feature) {
				return fmt.Errorf("the Cargo target %s(%s) requires the feature %q, which the manifest does not declare; fix the name or add it to [features]", target.logical, target.kind, feature)
			}
		}
		if target.skipped() {
			continue
		}
		if target.kind == benchKind && target.harness {
			return fmt.Errorf("the Cargo bench %s leaves the libtest harness enabled; benchmarks generate only with harness = false, otherwise keep a handwritten target", target.logical)
		}
		if previous, ok := seenNames[target.name]; ok {
			return fmt.Errorf("the Cargo target name %q is claimed by %s and %s; use distinct authoritative names", target.name, previous, target.kind)
		}
		seenNames[target.name] = target.kind
		if target.path == "" {
			continue
		}
		if previous, ok := seenPaths[target.path]; ok {
			return fmt.Errorf("the Cargo target path %q is claimed by %s and %s; one source may have only one owner", target.path, previous, target.name)
		}
		seenPaths[target.path] = target.name
	}
	return nil
}

type cargoDependency struct {
	external  bool
	label     string
	version   string
	depPath   string
	workspace bool
	renamed   bool
	crate     string
	cfgs      string
	targeted  bool
	outside   bool
}

const androidPlatformConstraint = "@platforms//os:android"

type cfgTarget struct {
	triple, os, family, arch, env, vendor, pointer string
}

var cfgTargets = []cfgTarget{
	{"x86_64-unknown-linux-gnu", "linux", "unix", "x86_64", "gnu", "unknown", "64"},
	{"aarch64-unknown-linux-gnu", "linux", "unix", "aarch64", "gnu", "unknown", "64"},
	{"aarch64-apple-darwin", "macos", "unix", "aarch64", "", "apple", "64"},
	{"x86_64-pc-windows-msvc", "windows", "windows", "x86_64", "msvc", "pc", "64"},
	{"aarch64-pc-windows-msvc", "windows", "windows", "aarch64", "msvc", "pc", "64"},
	{"x86_64-linux-android", "android", "unix", "x86_64", "", "unknown", "64"},
	{"aarch64-linux-android", "android", "unix", "aarch64", "", "unknown", "64"},
	{"x86_64-apple-ios", "ios", "unix", "x86_64", "", "apple", "64"},
	{"aarch64-apple-ios", "ios", "unix", "aarch64", "", "apple", "64"},
	{"aarch64-apple-ios-sim", "ios", "unix", "aarch64", "", "apple", "64"},
	{"x86_64-unknown-freebsd", "freebsd", "unix", "x86_64", "", "unknown", "64"},
	{"x86_64-unknown-netbsd", "netbsd", "unix", "x86_64", "", "unknown", "64"},
	{"x86_64-unknown-openbsd", "openbsd", "unix", "x86_64", "", "unknown", "64"},
	{"wasm32-unknown-unknown", "unknown", "wasm", "wasm32", "", "unknown", "32"},
	{"wasm32-wasip1", "wasi", "wasm", "wasm32", "p1", "unknown", "32"},
}

//go:embed platform_names.json
var platformNamesJSON []byte

var platformNames = sync.OnceValue(func() map[string]string {
	var names map[string]string
	if err := json.Unmarshal(platformNamesJSON, &names); err != nil {
		panic("platform_names.json: " + err.Error())
	}
	return names
})

const platformSetting = "@rules_dx//platforms:is_"

func selectKeys(c *config.Config, constraint string) string {
	keys := strings.Split(constraint, ",")
	for i, key := range keys {
		if name, ok := strings.CutPrefix(key, platformSetting); ok {
			keys[i] = common.RulesDxLabel(c, "platforms", "is_"+name).String()
		}
	}
	slices.Sort(keys)
	return strings.Join(keys, ",")
}

func cargoCfgPlatform(cfg string) (string, error) {
	cfg = strings.Join(strings.Fields(cfg), "")
	var matched []cfgTarget
	if inner, ok := strings.CutPrefix(cfg, "cfg("); ok && strings.HasSuffix(cfg, ")") {
		expr := strings.TrimSuffix(inner, ")")
		for _, t := range cfgTargets {
			evalOK, err := t.eval(expr)
			if err != nil {
				return "", fmt.Errorf("cannot parse %s: %v", cfg, err)
			}
			if evalOK {
				matched = append(matched, t)
			}
		}
	} else {
		for _, t := range cfgTargets {
			if t.triple == cfg {
				matched = append(matched, t)
			}
		}
	}
	if len(matched) == 0 {
		return "", fmt.Errorf("%s matches no supported target", cfg)
	}
	if len(matched) == len(cfgTargets) {
		return "", nil
	}
	count := map[string]int{}
	for _, t := range cfgTargets {
		count[t.os]++
	}
	matchedOS := map[string]int{}
	for _, t := range matched {
		matchedOS[t.os]++
	}
	var keys []string
	seenOS := map[string]bool{}
	for _, t := range matched {
		switch {
		case t.family == "wasm" || matchedOS[t.os] < count[t.os]:
			keys = append(keys, platformSetting+platformNames()[t.triple])
		case !seenOS[t.os]:
			seenOS[t.os] = true
			keys = append(keys, "@platforms//os:"+t.os)
		}
	}
	sort.Strings(keys)
	return strings.Join(keys, ","), nil
}

func (t cfgTarget) eval(expr string) (bool, error) {
	if expr == "" {
		return false, fmt.Errorf("empty cfg")
	}
	for _, op := range []string{"any", "all", "not"} {
		inner, ok := strings.CutPrefix(expr, op+"(")
		if !ok || !strings.HasSuffix(inner, ")") {
			continue
		}
		args := splitCfgArgs(strings.TrimSuffix(inner, ")"))
		if op == "not" && len(args) != 1 {
			return false, fmt.Errorf("not() takes one argument")
		}
		result := op == "all"
		for _, arg := range args {
			if arg == "" && len(args) == 1 {
				break
			}
			v, err := t.eval(arg)
			if err != nil {
				return false, err
			}
			switch op {
			case "any":
				result = result || v
			case "all":
				result = result && v
			default:
				result = !v
			}
		}
		return result, nil
	}
	key, value, hasValue := strings.Cut(expr, "=")
	if !hasValue {
		switch key {
		case "unix", "windows":
			return t.family == key, nil
		}
		return false, nil
	}
	value, ok := strings.CutPrefix(value, "\"")
	value, ok2 := strings.CutSuffix(value, "\"")
	if !ok || !ok2 {
		return false, fmt.Errorf("value in %q must be quoted", expr)
	}
	switch key {
	case "target_os":
		return t.os == value, nil
	case "target_family":
		return t.family == value, nil
	case "target_arch":
		return t.arch == value, nil
	case "target_env":
		return t.env == value, nil
	case "target_vendor":
		return t.vendor == value, nil
	case "target_pointer_width":
		return t.pointer == value, nil
	case "target_endian":
		return value == "little", nil
	}
	return false, nil
}

func splitCfgArgs(inner string) []string {
	depth, start := 0, 0
	var parts []string
	for i, r := range inner {
		switch r {
		case '(':
			depth++
		case ')':
			depth--
		case ',':
			if depth == 0 {
				parts = append(parts, inner[start:i])
				start = i + 1
			}
		}
	}
	return append(parts, inner[start:])
}

func (d cargoDependency) platformConstraint() string {
	if d.external || d.cfgs == "" {
		return ""
	}
	union := map[string]bool{}
	for cfg := range strings.SplitSeq(d.cfgs, "\n") {
		constraint, err := cargoCfgPlatform(cfg)
		if err != nil || constraint == "" {
			return ""
		}
		for k := range strings.SplitSeq(constraint, ",") {
			union[k] = true
		}
	}
	return strings.Join(slices.Sorted(maps.Keys(union)), ",")
}

func unionConstraint(first, second string) string {
	keys := slices.Concat(strings.Split(first, ","), strings.Split(second, ","))
	slices.Sort(keys)
	return strings.Join(slices.Compact(keys), ",")
}

func (m *cargoManifest) testDependency(name string) cargoDependency {
	normal, inNormal := m.normalDeps[name]
	dev, inDev := m.devDeps[name]
	switch {
	case !inNormal:
		return dev
	case !inDev || normal.external || dev.external:
		return normal
	case dev.platformConstraint() == "":
		normal.cfgs = ""
	case normal.platformConstraint() != "":
		normal.cfgs += "\n" + dev.cfgs
	}
	return normal
}

const rulesDxEdition = "2024"

func parseCargoManifest(manifestPath string, content []byte) (*cargoManifest, error) {
	manifest := &cargoManifest{
		edition:       "2015",
		normalDeps:    make(map[string]cargoDependency),
		devDeps:       make(map[string]cargoDependency),
		buildDeps:     make(map[string]cargoDependency),
		workspaceDeps: make(map[string]cargoDependency),
	}
	doc, err := decodeCargoTOML(manifestPath, content)
	if err != nil {
		return nil, err
	}
	manifest.features = doc.declaredFeatures()
	manifest.featureTable = doc.Features
	enabled := closeFeatures(doc.Features, "default")
	manifest.defaultCfgs = manifest.declaredOf(enabled)
	hasPackage := doc.Package != nil
	hasWorkspace := doc.Workspace != nil
	if pkg := doc.Package; pkg != nil {
		manifest.packageName = pkg.Name
		manifest.declaresEdition = pkg.Edition != nil
		manifest.auto = map[string]*bool{libraryKind: pkg.Autolib, binaryKind: pkg.Autobins, testKind: pkg.Autotests, exampleKind: pkg.Autoexamples}
		if pkg.Workspace != "" {
			manifest.workspacePath = path.Clean(pkg.Workspace)
		}
		for _, field := range []struct {
			name    string
			value   any
			to      *string
			inherit *bool
		}{
			{"version", pkg.Version, &manifest.version, &manifest.inheritVersion},
			{"edition", pkg.Edition, &manifest.edition, &manifest.inheritEdition},
			{"description", pkg.Description, &manifest.description, &manifest.inheritDesc},
		} {
			switch v := field.value.(type) {
			case nil:
			case string:
				*field.to = v
			case map[string]any:
				if len(v) != 1 || v["workspace"] != true {
					return nil, fmt.Errorf("rust: %s: package.%s must be a string or { workspace = true }", manifestPath, field.name)
				}
				*field.inherit = true
			default:
				return nil, fmt.Errorf("rust: %s: package.%s must be a string or { workspace = true }", manifestPath, field.name)
			}
		}
		switch v := pkg.Build.(type) {
		case nil:
		case bool:
			if v {
				manifest.build = &cargoBuild{path: "build.rs"}
			} else {
				manifest.build = &cargoBuild{disabled: true}
			}
		case string:
			manifest.build = &cargoBuild{path: path.Clean(v)}
		default:
			return nil, fmt.Errorf("rust: %s: package.build must be a path, true, or false", manifestPath)
		}
	}
	if ws := doc.Workspace; ws != nil {
		manifest.workspaceVersion = ws.Package.Version
		manifest.workspaceEdition = ws.Package.Edition
		manifest.workspaceDesc = ws.Package.Description
		for _, member := range ws.Members {
			manifest.workspaceMembers = append(manifest.workspaceMembers, path.Clean(member))
		}
		manifest.workspaceExclude = ws.Exclude
	}
	if doc.Lib != nil {
		target, cargoErr := cargoTargetFrom(manifestPath, libraryKind, *doc.Lib)
		if cargoErr != nil {
			return nil, cargoErr
		}
		manifest.targets = append(manifest.targets, target)
	}
	for _, group := range []struct {
		kind    string
		targets []cargoTOMLTarget
	}{
		{binaryKind, doc.Bin},
		{testKind, doc.Test},
		{exampleKind, doc.Example},
		{benchKind, doc.Bench},
	} {
		for _, raw := range group.targets {
			target, cargoErr := cargoTargetFrom(manifestPath, group.kind, raw)
			if cargoErr != nil {
				return nil, cargoErr
			}
			manifest.targets = append(manifest.targets, target)
		}
	}
	depFields, err := doc.cargoDepEntries(manifestPath)
	if err != nil {
		return nil, err
	}
	if buildErr := manifest.buildDependencies(manifestPath, depFields); buildErr != nil {
		return nil, buildErr
	}
	manifest.builtDeps = featureDeps(depFields, "dependencies", "build-dependencies")
	manifest.devFeatureDeps = featureDeps(depFields, "dev-dependencies")
	manifest.pathDeps = featureDeps(depFields, "dependencies", "build-dependencies", "dev-dependencies")
	manifest.sharedDeps = featureDeps(depFields, "workspace")
	manifest.selfDevCfgs = selfFeatures(manifest.packageName, manifest.devFeatureDeps)
	manifest.setTestCfgs(enabled)
	manifest.optionalDeps = make(map[string]bool)
	for _, table := range []string{"dependencies", "build-dependencies"} {
		for key, byCfg := range depFields[table] {
			if entry := byCfg[""]; entry != nil && entry.optional {
				manifest.optionalDeps[key] = true
			}
		}
	}
	manifest.workspaceRoot = hasWorkspace
	if manifest.packageName == "" {
		if hasWorkspace && !hasPackage {
			manifest.virtual = true
			return manifest, nil
		}
		return nil, fmt.Errorf("rust: %s: missing [package].name", manifestPath)
	}
	if _, crateErr := CrateName(manifest.packageName); crateErr != nil {
		return nil, fmt.Errorf("rust: %s: [package].name %q: %v", manifestPath, manifest.packageName, crateErr)
	}
	if _, normalizeErr := common.Normalize(manifest.packageName); normalizeErr != nil {
		return nil, fmt.Errorf("rust: %s: [package].name %q: %v", manifestPath, manifest.packageName, normalizeErr)
	}
	for i := range manifest.targets {
		target := &manifest.targets[i]
		if target.name == "" && target.path == "" && (target.kind == exampleKind || target.kind == benchKind) {
			return nil, fmt.Errorf("rust: %s: %s target needs a name or path", manifestPath, target.kind)
		}
		if target.name == "" {
			if target.path != "" && (target.kind == exampleKind || target.kind == benchKind) {
				target.name = strings.TrimSuffix(path.Base(target.path), ".rs")
			} else {
				target.name = manifest.packageName
			}
		}
		if setErr := target.setName(target.name); setErr != nil {
			return nil, fmt.Errorf("rust: %s: Cargo target %q: %v", manifestPath, target.name, setErr)
		}
	}
	manifest.markMissingFeatures(enabled)
	if resolveErr := manifest.resolveLibFlavors(); resolveErr != nil {
		return nil, fmt.Errorf("rust: %s: %v", manifestPath, resolveErr)
	}
	return manifest, nil
}

var crateTypeKinds = map[string]string{"cdylib": sharedKind, "staticlib": staticKind}

func isRlib(crateType string) bool { return crateType == "lib" || crateType == "rlib" }

func (m *cargoManifest) resolveLibFlavors() error {
	for i := range m.targets {
		target := &m.targets[i]
		if target.kind != libraryKind {
			continue
		}
		types := target.crateTypes
		conflict := fmt.Errorf("library %s sets proc-macro = true with crate-type = %q; declare one shape", target.logical, types)
		switch {
		case target.procMacro && len(types) == 0:
			target.flavor = "proc-macro"
		case len(types) == 0:
			target.flavor = ""
		case !target.procMacro && slices.ContainsFunc(types, isRlib):
			for _, crateType := range types {
				if isRlib(crateType) || slices.Contains(target.otherCrateTypes, crateType) {
					continue
				}
				if crateTypeKinds[crateType] == "" {
					return fmt.Errorf("library %s declares unsupported crate-type %q; keep a handwritten target", target.logical, crateType)
				}
				target.otherCrateTypes = append(target.otherCrateTypes, crateType)
			}
		case len(types) > 1:
			return fmt.Errorf("library %s declares multiple crate types %q; one source owner maps to one Bazel target, so keep a handwritten target", target.logical, types)
		default:
			switch types[0] {
			case "lib", "rlib":
				return conflict
			case "proc-macro":
				target.flavor = "proc-macro"
			case "cdylib":
				if target.procMacro {
					return conflict
				}
				target.flavor = "cdylib"
			case "staticlib":
				if target.procMacro {
					return conflict
				}
				target.flavor = "staticlib"
			default:
				return fmt.Errorf("library %s declares unsupported crate-type %q; keep a handwritten target", target.logical, types[0])
			}
		}
	}
	return nil
}

func cargoTargetFrom(manifestPath, kind string, raw cargoTOMLTarget) (cargoTarget, error) {
	target := cargoTarget{kind: kind, name: raw.Name, harness: true}
	table := "[[" + kind + "]]"
	if kind == libraryKind {
		table = "[lib]"
	}
	if raw.Path != nil {
		target.path = path.Clean(*raw.Path)
	}
	if raw.Harness != nil {
		if kind == exampleKind {
			return target, fmt.Errorf("rust: %s: [[example]] has no harness key; declare test = true for a libtest wrapper or keep the example handwritten", manifestPath)
		}
		target.harness = *raw.Harness
	}
	if kind == exampleKind && raw.Test != nil {
		target.exampleTest = *raw.Test
	}
	if kind != libraryKind {
		for field, set := range map[string]bool{"crate-type": raw.CrateType != nil, "proc-macro": raw.ProcMacro != nil} {
			if set {
				return target, fmt.Errorf("rust: %s: %s: unsupported Cargo target field %q; use a kept handwritten target", manifestPath, table, field)
			}
		}
	}
	if raw.CrateType != nil {
		target.crateTypes = *raw.CrateType
	}
	if raw.ProcMacro != nil {
		target.procMacro = *raw.ProcMacro
	}
	if raw.RequiredFeatures != nil && kind != libraryKind {
		target.requiredFeatures = *raw.RequiredFeatures
	}
	return target, nil
}

func (m *cargoManifest) buildDependencies(manifestPath string, depFields map[string]map[string]map[string]*cargoDepEntry) error {
	targets := map[string]map[string]cargoDependency{
		"dependencies":       m.normalDeps,
		"dev-dependencies":   m.devDeps,
		"build-dependencies": m.buildDeps,
		"workspace":          m.workspaceDeps,
	}
	for _, table := range cargoDepTables {
		entries := depFields[table]
		for _, key := range slices.Sorted(maps.Keys(entries)) {
			variants := entries[key]
			cfgs := slices.Sorted(maps.Keys(variants))
			var chosen cargoDependency
			var first *cargoDepEntry
			for i, cfg := range cfgs {
				entry := variants[cfg]
				dep, err := buildCargoDependency(manifestPath, entry)
				if err != nil {
					return err
				}
				if cfg != "" && !dep.external {
					if _, cargoErr := cargoCfgPlatform(cfg); cargoErr != nil {
						return fmt.Errorf("rust: %s: %s: %v; keep a handwritten target", manifestPath, entry.keyPath, cargoErr)
					}
				}
				if i == 0 {
					chosen, first = dep, entry
					chosen.targeted = cfg != ""
					if cfg != "" && !dep.external {
						chosen.cfgs = cfg
					}
					continue
				}
				if first.cfg == "" {
					continue
				}
				if !dep.external {
					chosen.cfgs += "\n" + cfg
				}
				if dep.external && chosen.external {
					continue
				}
				same := dep.external == chosen.external && dep.label == chosen.label && dep.depPath == chosen.depPath && dep.workspace == chosen.workspace && dep.renamed == chosen.renamed
				if same && !dep.external && dep.version != chosen.version {
					same = false
				}
				if !same {
					return fmt.Errorf("rust: %s: %s differs from %s; declare one form or keep a handwritten target", manifestPath, entry.keyPath, first.keyPath)
				}
			}
			crate, err := CrateName(key)
			if err != nil {
				return fmt.Errorf("rust: %s: dependency %q: %v", manifestPath, key, err)
			}
			targets[table][crate] = chosen
		}
	}
	return nil
}

func buildCargoDependency(manifestPath string, entry *cargoDepEntry) (cargoDependency, error) {
	dep := cargoDependency{external: true, label: entry.key, version: entry.version}
	if entry.depPath != nil {
		dep.external = false
		dep.depPath = *entry.depPath
	}
	if entry.pkg != nil {
		dep.label = *entry.pkg
		dep.renamed = true
	}
	if entry.workspace != nil {
		if *entry.workspace && entry.pkg != nil {
			return dep, fmt.Errorf("rust: %s: %s sets both workspace = true and package; set package in [workspace.dependencies]", manifestPath, entry.keyPath)
		}
		dep.workspace = *entry.workspace
	}
	return dep, nil
}

func (m *cargoManifest) inheritsWorkspace() (string, bool) {
	var names []string
	for _, depMap := range []map[string]cargoDependency{m.normalDeps, m.devDeps, m.buildDeps} {
		for _, dep := range depMap {
			if dep.workspace {
				names = append(names, dep.label)
			}
		}
	}
	switch {
	case len(names) > 0:
		sort.Strings(names)
		return fmt.Sprintf("dependency %q", names[0]), true
	case m.inheritVersion:
		return "package.version", true
	case m.inheritEdition:
		return "package.edition", true
	case m.inheritDesc:
		return "package.description", true
	}
	return "", false
}

func (m *cargoManifest) inheritWorkspacePackage(rootRel string, root *cargoManifest) error {
	for _, field := range []struct {
		name    string
		inherit bool
		from    string
		to      *string
	}{
		{"version", m.inheritVersion, root.workspaceVersion, &m.version},
		{"edition", m.inheritEdition, root.workspaceEdition, &m.edition},
		{"description", m.inheritDesc, root.workspaceDesc, &m.description},
	} {
		if !field.inherit {
			continue
		}
		if field.from == "" {
			return fmt.Errorf("package.%s sets workspace = true but %s has no [workspace.package] %s", field.name, path.Join(rootRel, cargoManifestFile), field.name)
		}
		*field.to = field.from
	}
	return nil
}

func (m *cargoManifest) inheritWorkspaceDeps(memberRel, rootRel string, root *cargoManifest) error {
	for _, depMap := range []map[string]cargoDependency{m.normalDeps, m.devDeps, m.buildDeps} {
		keys := slices.Sorted(maps.Keys(depMap))
		for _, key := range keys {
			dep := depMap[key]
			if !dep.workspace {
				continue
			}
			inherited, ok := root.workspaceDeps[key]
			if !ok {
				return fmt.Errorf("dependency %q sets workspace = true but %s has no [workspace.dependencies] entry", dep.label, path.Join(rootRel, cargoManifestFile))
			}
			dep.external = inherited.external
			dep.label = inherited.label
			dep.version = inherited.version
			dep.renamed = inherited.renamed
			dep.depPath = ""
			if !inherited.external {
				dep.depPath = relSlashPath(memberRel, path.Join(rootRel, inherited.depPath))
			}
			depMap[key] = dep
		}
	}
	return nil
}

func relSlashPath(from, to string) string {
	split := func(p string) []string {
		p = path.Clean(p)
		if p == "." || p == "" {
			return nil
		}
		return strings.Split(p, "/")
	}
	fromParts, toParts := split(from), split(to)
	shared := 0
	for shared < len(fromParts) && shared < len(toParts) && fromParts[shared] == toParts[shared] {
		shared++
	}
	var out []string
	for range fromParts[shared:] {
		out = append(out, "..")
	}
	out = append(out, toParts[shared:]...)
	if len(out) == 0 {
		return "."
	}
	return strings.Join(out, "/")
}

func versionReqSatisfied(version, req string) bool {
	req = strings.TrimSpace(req)
	if req == "" || req == "*" {
		return true
	}
	for clause := range strings.SplitSeq(req, ",") {
		if !evalVersionClause(version, strings.TrimSpace(clause)) {
			return false
		}
	}
	return true
}

func evalVersionClause(version, clause string) bool {
	bound := ""
	rest := clause
	for _, op := range []string{">=", "<=", ">", "<", "=", "^", "~"} {
		if strings.HasPrefix(clause, op) {
			bound = op
			rest = strings.TrimSpace(strings.TrimPrefix(clause, op))
			break
		}
	}
	want, n, ok := parsePartial(rest)
	if !ok || n == 0 {
		return true
	}
	current := parseSemver(version)
	if current[0] < 0 {
		return false
	}
	wildcard := bound == "" && n < 3 && strings.ContainsAny(rest, "*xX")
	hi := bumpAt(want, n)
	atLeast := compareSemver(current, want) >= 0
	switch bound {
	case ">=":
		return atLeast
	case "<":
		return compareSemver(current, want) < 0
	case "<=":
		if n < 3 {
			return compareSemver(current, hi) < 0
		}
		return compareSemver(current, want) <= 0
	case ">":
		if n < 3 {
			return compareSemver(current, hi) >= 0
		}
		return compareSemver(current, want) > 0
	case "=":
		return atLeast && compareSemver(current, hi) < 0
	case "~":
		return atLeast && compareSemver(current, bumpAt(want, min(n, 2))) < 0
	default:
		if wildcard {
			return atLeast && compareSemver(current, hi) < 0
		}
		return atLeast && compareSemver(current, caretUpper(want, n)) < 0
	}
}

func parsePartial(s string) (v [3]int, n int, ok bool) {
	if idx := strings.IndexAny(s, "-+"); idx >= 0 {
		s = s[:idx]
	}
	s = strings.TrimSpace(s)
	if s == "" {
		return v, 0, false
	}
	for i, part := range strings.Split(s, ".") {
		part = strings.TrimSpace(part)
		if part == "*" || part == "x" || part == "X" {
			return v, n, true
		}
		if i >= 3 {
			break
		}
		number, err := strconv.Atoi(part)
		if err != nil || number < 0 {
			return v, 0, false
		}
		v[i] = number
		n++
	}
	return v, n, true
}

func bumpAt(v [3]int, n int) [3]int {
	v[n-1]++
	for i := n; i < 3; i++ {
		v[i] = 0
	}
	return v
}

func parseSemver(version string) [3]int {
	var out [3]int
	core := version
	if idx := strings.IndexAny(core, "-+"); idx >= 0 {
		core = core[:idx]
	}
	for i, part := range strings.Split(core, ".") {
		if i >= 3 {
			break
		}
		number, err := strconv.Atoi(strings.TrimSpace(part))
		if err != nil {
			return [3]int{-1, -1, -1}
		}
		out[i] = number
	}
	return out
}

func compareSemver(a, b [3]int) int {
	for i := range 3 {
		if a[i] != b[i] {
			if a[i] < b[i] {
				return -1
			}
			return 1
		}
	}
	return 0
}

func caretUpper(want [3]int, n int) [3]int {
	switch {
	case want[0] > 0 || n == 1:
		return bumpAt(want, 1)
	case want[1] > 0 || n == 2:
		return bumpAt(want, 2)
	default:
		return bumpAt(want, 3)
	}
}

func (m *cargoManifest) markMissingFeatures(enabled map[string]bool) {
	for i := range m.targets {
		target := &m.targets[i]
		target.missingFeatures = nil
		for _, feature := range target.requiredFeatures {
			if !enabled[feature] {
				target.missingFeatures = append(target.missingFeatures, feature)
			}
		}
	}
}
