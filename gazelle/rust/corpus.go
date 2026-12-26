package rust

import (
	"bytes"
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"
	bzl "github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const corpusKind = "real_source_target"

const corpusDirective = "dx_rust_corpus"

const corpusName = "corpus_sources"

const corpusTag = "corpus"

var errComputedIgnore = errors.New("ignore_directories needs one list of string literals")

func corpusKinds() map[string]rule.KindInfo {
	return map[string]rule.KindInfo{
		corpusKind: {
			MatchAttrs: []string{"name"},
			NonEmptyAttrs: map[string]bool{
				"markdown_srcs": true,
				"starlark_srcs": true,
				"toml_srcs":     true,
				"json_srcs":     true,
				"links":         true,
			},
			MergeableAttrs: map[string]bool{
				"markdown_srcs": true,
				"starlark_srcs": true,
				"toml_srcs":     true,
				"json_srcs":     true,
				"links":         true,
				"tags":          true,
			},
		},
	}
}

func corpusLoads(rulesRepo string) rule.LoadInfo {
	return rule.LoadInfo{
		Name:    "@" + rulesRepo + "//core/quality:fixtures.bzl",
		Symbols: []string{"real_source_target"},
	}
}

const (
	moduleSrcsKind      = "module_srcs"
	moduleSrcsName      = "module_srcs"
	moduleSrcsDirective = "dx_module_srcs"
)

//go:embed unshipped_packages.json
var unshippedPackagesJSON []byte

var unshippedPackages = sync.OnceValue(func() []string {
	var patterns []string
	if err := json.Unmarshal(unshippedPackagesJSON, &patterns); err != nil {
		panic("unshipped_packages.json: " + err.Error())
	}
	return patterns
})

func moduleSrcsLoads() rule.LoadInfo {
	return rule.LoadInfo{Name: "//tools/testing:module_srcs.bzl", Symbols: []string{moduleSrcsKind}}
}

func (l *rustLang) planModuleSrcs(args language.GenerateArgs) ([]*rule.Rule, error) {
	if args.File == nil && len(args.OtherGen) == 0 {
		return nil, nil
	}
	if args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool { return r.Name() == moduleSrcsName }) {
		return nil, nil
	}
	if globMatchesAny(unshippedPackages(), args.Rel) {
		root, err := l.cargoManifestAt(args.Config.RepoRoot, "")
		if err != nil {
			return nil, err
		}
		if root == nil || !globMatchesAny(root.workspaceMembers, args.Rel) {
			return nil, nil
		}
	}
	return []*rule.Rule{rule.NewRule(moduleSrcsKind, moduleSrcsName)}, nil
}

type corpusPlan struct {
	gen  []*rule.Rule
	errs []common.GenerationError
}

func (p *corpusPlan) fail(pkg common.PackageRef, format string, args ...any) {
	p.errs = append(p.errs, common.GenerationError{Language: languageName, Package: pkg, Message: fmt.Sprintf(format, args...)})
}

func (l *rustLang) FinishPackage(args language.GenerateArgs) (language.GenerateResult, []common.GenerationError) {
	defer common.OriginalKinds(args, l.Kinds())()
	plan := &corpusPlan{}
	if corpusEnabled(args.Config) {
		plan = planCorpus(args)
	}
	common.MarkFixtureTestonly(args, plan.gen...)
	if moduleSrcsEnabled(args.Config) {
		gen, err := l.planModuleSrcs(args)
		if err != nil {
			plan.fail(common.InPackage(args.Rel), "%v", err)
			return language.GenerateResult{}, plan.errs
		}
		plan.gen = append(plan.gen, gen...)
	}
	if err := common.CheckClaims(args.File, args.OtherGen, generatedClaims(args.Rel, plan.gen)); err != nil {
		plan.fail(common.InPackage(args.Rel), "rust: %s: %v", args.Rel, err)
		return language.GenerateResult{}, plan.errs
	}
	return language.GenerateResult{
		Gen:     plan.gen,
		Imports: make([]any, len(plan.gen)),
		Empty:   staleCorpus(args, plan.gen),
	}, plan.errs
}

func staleCorpus(args language.GenerateArgs, gen []*rule.Rule) []*rule.Rule {
	existing := common.ExistingRule(args.File, corpusKind, corpusName)
	if existing == nil || ruleKeys(gen)[ruleKey(existing)] || common.HasComputedSources(existing) || common.ConsumesGenerated(args)(existing) {
		return nil
	}
	return []*rule.Rule{rule.NewRule(corpusKind, corpusName)}
}

var ownedAttrs = map[string][]string{
	corpusKind:     {"javascript_srcs", "jsx_srcs", "typescript_srcs", "tsx_srcs", "json_srcs", "python_srcs", "python_stub_srcs", "rust_srcs", "starlark_srcs", "toml_srcs", "markdown_srcs"},
	"json_library": {"srcs"},
	"toml_library": {"srcs"},
}

func planCorpus(args language.GenerateArgs) *corpusPlan {
	plan := &corpusPlan{}
	rel := args.Rel
	if rel == "node_modules" || strings.Contains(rel, "/node_modules/") || strings.HasPrefix(rel, "node_modules/") {
		return plan
	}
	if args.File == nil && len(args.OtherGen) == 0 {
		return plan
	}
	existing := map[string]*rule.Rule{}
	if args.File != nil {
		for _, r := range args.File.Rules {
			existing[r.Name()] = r
		}
	}
	fixtureOwned := map[string]bool{}
	for _, r := range existing {
		if r.Name() == corpusName {
			continue
		}
		for _, attr := range ownedAttrs[r.Kind()] {
			for _, src := range r.AttrStrings(attr) {
				if src == "" || strings.Contains(src, "*") || strings.HasPrefix(src, "//") || strings.HasPrefix(src, "@") || strings.HasPrefix(src, ":") {
					continue
				}
				fixtureOwned[src] = true
			}
		}
	}
	for src := range foreignCorpusFiles(args.Config, rel) {
		fixtureOwned[src] = true
	}
	if rel == "" {
		for _, name := range madeByDx(args.Config.RepoRoot, plan.fail) {
			fixtureOwned[name] = true
		}
	}
	current := existing[corpusName]
	if current != nil && current.Kind() != corpusKind {
		return plan
	}
	if current == nil {
		current = rule.NewRule(corpusKind, corpusName)
	}
	siblingSet := map[string]bool{}
	for _, s := range current.AttrStrings("links") {
		siblingSet[s] = true
	}
	localSiblings := map[string]bool{}
	for s := range siblingSet {
		if s == "" || strings.HasPrefix(s, "//") || strings.HasPrefix(s, "@") || strings.HasPrefix(s, ":") || strings.Contains(s, "*") {
			continue
		}
		localSiblings[s] = true
	}
	collected := map[string][]string{
		"markdown": {},
		"starlark": {},
		"toml":     {},
		"json":     {},
	}
	seen := map[string]bool{}
	add := func(typ, pkgRel string) {
		if pkgRel == "" || seen[typ+"\x00"+pkgRel] {
			return
		}
		if fixtureOwned[pkgRel] || localSiblings[pkgRel] {
			return
		}
		seen[typ+"\x00"+pkgRel] = true
		collected[typ] = append(collected[typ], pkgRel)
	}
	walkErr := common.WalkDir(args.Config, rel, func(name string, entry fs.DirEntry, err error) error {
		if err != nil {
			common.NoteSkipped(languageName, name, err)
			return nil
		}
		if entry.IsDir() {
			if name == rel {
				return nil
			}
			base := entry.Name()
			if strings.HasPrefix(base, ".") || base == "bazel-bin" || base == "bazel-out" || base == "bazel-testlogs" || base == "node_modules" {
				return fs.SkipDir
			}
			if common.IsPackage(args.Config, name) {
				return fs.SkipDir
			}
			return nil
		}
		slash := relativeTo(rel, name)
		if slash == "" {
			slash = "."
		}
		typ := corpusType(path.Base(slash))
		if typ == "" || skipCorpusFile(slash) || fixtureOwned[slash] || localSiblings[slash] {
			return nil
		}
		if checkErr := checkRegular(args.Config, name, entry); checkErr != nil {
			if common.Lists(args.File, corpusKinds(), func(src string) bool { return src == slash }) {
				common.FailRead(plan.fail, languageName, rel, slash, checkErr)
			}
			return nil
		}
		add(typ, slash)
		return nil
	})
	if walkErr != nil {
		common.NoteSkipped(languageName, rel, walkErr)
	}
	if args.File != nil {
		for _, file := range excludedStarlark(args, plan.fail) {
			add("starlark", file)
		}
	}
	for _, src := range current.AttrStrings("json_srcs") {
		if src == "" || strings.Contains(src, "*") || strings.HasPrefix(src, "//") || strings.HasPrefix(src, "@") || strings.HasPrefix(src, ":") {
			continue
		}
		add("json", src)
	}
	for typ := range collected {
		for _, src := range current.AttrStrings(typ + "_srcs") {
			if strings.HasPrefix(src, "//") {
				add(typ, src)
			}
		}
	}
	for _, typ := range collected {
		sort.Strings(typ)
	}
	if !seen["starlark\x00BUILD.bazel"] {
		if _, ok := fixtureOwned["BUILD.bazel"]; !ok {
			if _, found := localSiblings["BUILD.bazel"]; !found {
				collected["starlark"] = append(collected["starlark"], "BUILD.bazel")
				sort.Strings(collected["starlark"])
			}
		}
	}
	siblings := slices.Sorted(maps.Keys(siblingSet))
	r := rule.NewRule(corpusKind, corpusName)
	for typ, srcs := range collected {
		attr := typ + "_srcs"
		old := current.Attr(attr)
		if _, literal := old.(*bzl.ListExpr); len(srcs) > 0 || old != nil && !literal {
			r.SetAttr(attr, common.KeepSelects(label.New("", rel, corpusName), srcs))
		}
	}
	if len(siblings) > 0 {
		r.SetAttr("links", siblings)
	}
	if r.IsEmpty(corpusKinds()[corpusKind]) {
		return plan
	}
	r.SetAttr("tags", corpusTags(current))
	plan.gen = append(plan.gen, r)
	return plan
}

func corpusTags(existing *rule.Rule) []string {
	set := map[string]bool{corpusTag: true}
	for _, tag := range existing.AttrStrings("tags") {
		set[tag] = true
	}
	return slices.Sorted(maps.Keys(set))
}

func skipCorpusFile(slash string) bool {
	base := path.Base(slash)
	return (strings.HasPrefix(slash, "paket.") && strings.HasSuffix(slash, ".bzl")) ||
		strings.HasSuffix(slash, ".lock") ||
		strings.HasPrefix(base, ".") ||
		strings.Contains(slash, ".local.")
}

func madeByDx(root string, fail common.FailFunc) []string {
	data, _ := common.ReadReported(fail, languageName, root, "", ".gitignore")
	var names []string
	inBlock := false
	for line := range strings.SplitSeq(string(data), "\n") {
		line = strings.TrimSpace(line)
		switch {
		case line == "# dx:begin":
			inBlock = true
		case inBlock && line == "# dx:end":
			return names
		case inBlock:
			names = append(names, strings.TrimPrefix(line, "/"))
		}
	}
	return names
}

func checkRegular(c *config.Config, name string, entry fs.DirEntry) error {
	if entry.Type().IsRegular() {
		return nil
	}
	if err := common.CheckRegular(filepath.Join(c.RepoRoot, filepath.FromSlash(name))); errors.Is(err, common.ErrNotRegular) {
		return err
	}
	return nil
}

func corpusType(base string) string {
	switch {
	case isStarlarkSource(base):
		return "starlark"
	case strings.HasSuffix(base, ".md"):
		return "markdown"
	case strings.HasSuffix(base, ".toml"):
		return "toml"
	}
	return ""
}

func isStarlarkSource(base string) bool {
	return base == "BUILD.bazel" || strings.HasSuffix(base, ".BUILD.bazel") || base == "MODULE.bazel" || strings.HasSuffix(base, ".bzl")
}

func relativeTo(base, rel string) string {
	if base == "" {
		return rel
	}
	return strings.TrimPrefix(strings.TrimPrefix(rel, base), "/")
}

type ignoredDirs struct {
	paths    map[string]bool
	patterns []string
}

func (i *ignoredDirs) has(dir string) bool {
	return i.paths[dir] || globMatchesAny(i.patterns, dir)
}

func bazelIgnored(root string, fail common.FailFunc) *ignoredDirs {
	ignored := &ignoredDirs{paths: map[string]bool{}}
	data, _ := common.ReadReported(fail, languageName, root, "", ".bazelignore")
	for line := range strings.SplitSeq(string(data), "\n") {
		line = strings.TrimSpace(line)
		if line != "" && !strings.HasPrefix(line, "#") {
			ignored.paths[path.Clean(line)] = true
		}
	}
	data, _ = common.ReadReported(fail, languageName, root, "", "REPO.bazel")
	patterns, err := ignorePatterns(data)
	if err != nil {
		common.FailRead(fail, languageName, "", "REPO.bazel", err)
	}
	ignored.patterns = patterns
	return ignored
}

func ignorePatterns(data []byte) ([]string, error) {
	file, err := bzl.ParseDefault("REPO.bazel", data)
	if err != nil {
		return nil, err
	}
	var patterns []string
	for _, stmt := range file.Stmt {
		call, isCall := stmt.(*bzl.CallExpr)
		if !isCall {
			continue
		}
		if name, isName := call.X.(*bzl.Ident); !isName || name.Name != "ignore_directories" {
			continue
		}
		if len(call.List) != 1 {
			return nil, errComputedIgnore
		}
		list, isList := call.List[0].(*bzl.ListExpr)
		if !isList {
			return nil, errComputedIgnore
		}
		for _, item := range list.List {
			pattern, isString := item.(*bzl.StringExpr)
			if !isString {
				return nil, errComputedIgnore
			}
			patterns = append(patterns, pattern.Value)
		}
	}
	return patterns, nil
}

type starlarkOwner struct {
	files map[string]bool
	globs []rule.GlobValue
}

func (o *starlarkOwner) add(expr bzl.Expr) {
	switch e := expr.(type) {
	case *bzl.StringExpr:
		o.files[e.Value] = true
	case *bzl.ListExpr:
		for _, item := range e.List {
			o.add(item)
		}
	case *bzl.BinaryExpr:
		if e.Op == "+" {
			o.add(e.X)
			o.add(e.Y)
		}
	case *bzl.CallExpr:
		if glob, ok := rule.ParseGlobExpr(e); ok {
			o.globs = append(o.globs, glob)
		}
	}
}

func (o *starlarkOwner) owns(target string) bool {
	if o.files[target] {
		return true
	}
	for _, glob := range o.globs {
		if globMatchesAny(glob.Patterns, target) && !globMatchesAny(glob.Excludes, target) {
			return true
		}
	}
	return false
}

func globMatchesAny(patterns []string, target string) bool {
	for _, pattern := range patterns {
		if common.MatchGlob(pattern, target) {
			return true
		}
	}
	return false
}

func starlarkSrcs(repoRoot, pkg string, fail common.FailFunc) *starlarkOwner {
	owner := &starlarkOwner{files: map[string]bool{}}
	dir := filepath.Join(repoRoot, filepath.FromSlash(pkg))
	for _, name := range []string{"BUILD.bazel", "BUILD"} {
		if !common.RegularFile(filepath.Join(dir, name)) {
			continue
		}
		data, ok := common.ReadReported(fail, languageName, dir, pkg, name)
		if !ok {
			continue
		}
		file, err := rule.LoadData(name, "", data)
		if err != nil {
			continue
		}
		for _, r := range file.Rules {
			if srcs := r.Attr("starlark_srcs"); srcs != nil {
				owner.add(srcs)
			}
			if r.Kind() == "starlark_library" {
				owner.add(r.Attr("srcs"))
			}
		}
	}
	return owner
}

func excludedStarlark(args language.GenerateArgs, fail common.FailFunc) []string {
	var labels []string
	var ignored *ignoredDirs
	packages := map[string]string{".": "."}
	var packageOf func(dir string) string
	packageOf = func(dir string) string {
		if pkg, ok := packages[dir]; ok {
			return pkg
		}
		pkg := dir
		if !common.HasBuildFile(args.Config, path.Join(args.Rel, dir)) {
			pkg = packageOf(path.Dir(dir))
		}
		packages[dir] = pkg
		return pkg
	}
	owned := map[string]*starlarkOwner{}
	for _, directive := range args.File.Directives {
		if directive.Key != "exclude" || strings.ContainsAny(directive.Value, "*?[{") {
			continue
		}
		topAbs := filepath.Join(args.Dir, filepath.FromSlash(directive.Value))
		if info, err := os.Stat(topAbs); err != nil || !info.IsDir() {
			continue
		}
		topLocal, err := filepath.Rel(args.Dir, topAbs)
		if err != nil {
			continue
		}
		top := path.Join(args.Rel, directive.Value)
		if ignored == nil {
			ignored = bazelIgnored(args.Config.RepoRoot, fail)
		}
		walkErr := common.WalkDir(args.Config, top, func(name string, entry fs.DirEntry, err error) error {
			if err != nil {
				common.NoteSkipped(languageName, name, err)
				return nil
			}
			slash := path.Join(filepath.ToSlash(topLocal), relativeTo(top, name))
			if entry.IsDir() {
				base := entry.Name()
				if strings.HasPrefix(base, ".") || strings.HasPrefix(base, "bazel-") || base == "node_modules" || ignored.has(path.Join(args.Rel, slash)) {
					return fs.SkipDir
				}
				return nil
			}
			if skipCorpusFile(slash) || !isStarlarkSource(path.Base(slash)) || checkRegular(args.Config, name, entry) != nil {
				return nil
			}
			pkg := packageOf(path.Dir(slash))
			if pkg == "." {
				return nil
			}
			target := strings.TrimPrefix(slash, pkg+"/")
			if foreignCorpusFiles(args.Config, path.Join(args.Rel, pkg))[target] {
				return nil
			}
			if owned[pkg] == nil {
				owned[pkg] = starlarkSrcs(args.Config.RepoRoot, path.Join(args.Rel, pkg), fail)
			}
			if owned[pkg].owns(target) {
				return nil
			}
			labels = append(labels, "//"+path.Join(args.Rel, pkg)+":"+target)
			return nil
		})
		if walkErr != nil {
			common.NoteSkipped(languageName, top, walkErr)
		}
	}
	return labels
}

var (
	foreignCorpusMu  sync.Mutex
	foreignCorpusIdx = map[string]map[string]map[string]bool{}
)

func foreignCorpusFiles(c *config.Config, rel string) map[string]bool {
	if c == nil || c.RepoRoot == "" {
		return nil
	}
	foreignCorpusMu.Lock()
	defer foreignCorpusMu.Unlock()
	index, ok := foreignCorpusIdx[c.RepoRoot]
	if !ok {
		index = indexForeignCorpus(c)
		foreignCorpusIdx[c.RepoRoot] = index
	}
	return index[rel]
}

func indexForeignCorpus(c *config.Config) map[string]map[string]bool {
	index := map[string]map[string]bool{}
	walkErr := common.WalkDir(c, "", func(rel string, entry fs.DirEntry, err error) error {
		if err != nil {
			common.NoteSkipped(languageName, rel, err)
			return nil
		}
		base := entry.Name()
		if entry.IsDir() {
			if rel != "" && (strings.HasPrefix(base, ".") || strings.HasPrefix(base, "bazel-") || base == "node_modules") {
				return fs.SkipDir
			}
			return nil
		}
		if (base != "BUILD.bazel" && base != "BUILD") || checkRegular(c, rel, entry) != nil {
			return nil
		}
		name := filepath.Join(c.RepoRoot, filepath.FromSlash(rel))
		data, err := os.ReadFile(name)
		if err != nil {
			common.NoteSkipped(languageName, rel, err)
			return nil
		}
		if !bytes.Contains(data, []byte("\""+corpusName+"\"")) {
			return nil
		}
		file, err := rule.LoadData(name, "", data)
		if err != nil {
			return nil
		}
		for _, r := range file.Rules {
			if r.Kind() != corpusKind || r.Name() != corpusName {
				continue
			}
			for _, attr := range r.AttrKeys() {
				if !strings.HasSuffix(attr, "_srcs") {
					continue
				}
				for _, src := range r.AttrStrings(attr) {
					pkg, target, ok := strings.Cut(strings.TrimPrefix(src, "//"), ":")
					if !strings.HasPrefix(src, "//") || !ok || target == "" {
						continue
					}
					if index[pkg] == nil {
						index[pkg] = map[string]bool{}
					}
					index[pkg][target] = true
				}
			}
		}
		return nil
	})
	if walkErr != nil {
		common.NoteSkipped(languageName, "", walkErr)
	}
	return index
}
