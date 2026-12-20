package rust

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"sort"
	"strings"
	"sync"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"
	bzl "github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const corpusKind = "real_source_target"

const corpusDirective = "dx_rust_corpus"

func isGeneratedCorpusName(name string) bool {
	switch name {
	case "corpus_markdown", "corpus_starlark", "corpus_toml", "corpus_json":
		return true
	}
	return false
}

const corpusTag = "corpus"

func corpusKinds() map[string]rule.KindInfo {
	return map[string]rule.KindInfo{
		corpusKind: {
			MatchAttrs: []string{"name"},
			NonEmptyAttrs: map[string]bool{
				"markdown_srcs":     true,
				"starlark_srcs":     true,
				"toml_srcs":         true,
				"json_srcs":         true,
				"markdown_siblings": true,
			},
			MergeableAttrs: map[string]bool{
				"markdown_srcs":     true,
				"starlark_srcs":     true,
				"toml_srcs":         true,
				"json_srcs":         true,
				"markdown_siblings": true,
				"tags":              true,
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

type corpusPlan struct {
	gen  []*rule.Rule
	errs []error
}

func planCorpus(args language.GenerateArgs, hasOtherGen bool) *corpusPlan {
	plan := &corpusPlan{}
	rel := args.Rel
	if rel == "node_modules" || strings.Contains(rel, "/node_modules/") || strings.HasPrefix(rel, "node_modules/") {
		return plan
	}
	hasOtherGen = hasOtherGen || len(args.OtherGen) > 0
	if args.File == nil && !hasOtherGen {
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
		if r.Kind() != corpusKind {
			continue
		}
		name := r.Name()
		if strings.HasPrefix(name, "corpus_") {
			continue
		}
		for _, attr := range []string{"javascript_srcs", "jsx_srcs", "typescript_srcs", "tsx_srcs", "json_srcs", "python_srcs", "python_stub_srcs", "rust_srcs", "starlark_srcs", "toml_srcs", "markdown_srcs"} {
			for _, src := range r.AttrStrings(attr) {
				if src == "" || strings.Contains(src, "*") || strings.HasPrefix(src, "//") || strings.HasPrefix(src, "@") || strings.HasPrefix(src, ":") {
					continue
				}
				fixtureOwned[src] = true
			}
		}
	}
	foreign, err := foreignCorpusFiles(args.Config, rel)
	if err != nil {
		plan.errs = append(plan.errs, err)
	}
	for src := range foreign {
		fixtureOwned[src] = true
	}
	siblingSet := map[string]bool{}
	if r, ok := existing["corpus_markdown"]; ok && r.Kind() == corpusKind {
		for _, s := range r.AttrStrings("markdown_siblings") {
			siblingSet[s] = true
		}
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
	_ = common.WalkDir(args.Config, rel, func(name string, entry fs.DirEntry, err error) error {
		if err != nil {
			plan.errs = append(plan.errs, fmt.Errorf("rust: cannot read corpus directory %s: %w", filepath.Join(args.Config.RepoRoot, filepath.FromSlash(name)), err))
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
			if hasBuildFile(args.Config, name) {
				return fs.SkipDir
			}
			return nil
		}
		slash := relativeTo(rel, name)
		if slash == "" {
			slash = "."
		}
		if skipCorpusFile(slash) {
			return nil
		}
		base := path.Base(slash)
		switch {
		case isStarlarkSource(base):
			add("starlark", slash)
		case strings.HasSuffix(base, ".md"):
			add("markdown", slash)
		case strings.HasSuffix(base, ".toml"):
			add("toml", slash)
		case strings.HasSuffix(base, ".json"):
			return nil
		}
		return nil
	})
	if args.File != nil {
		for _, label := range excludedStarlark(args) {
			add("starlark", label)
		}
	}
	if r, ok := existing["corpus_json"]; ok && r.Kind() == corpusKind {
		for _, src := range r.AttrStrings("json_srcs") {
			if src == "" || strings.Contains(src, "*") || strings.HasPrefix(src, "//") || strings.HasPrefix(src, "@") || strings.HasPrefix(src, ":") {
				continue
			}
			if fixtureOwned[src] || localSiblings[src] {
				continue
			}
			if !seen["json\x00"+src] {
				seen["json\x00"+src] = true
				collected["json"] = append(collected["json"], src)
			}
		}
	}
	for typ, attr := range map[string]string{"markdown": "markdown_srcs", "starlark": "starlark_srcs", "toml": "toml_srcs", "json": "json_srcs"} {
		if r, ok := existing["corpus_"+typ]; ok && r.Kind() == corpusKind {
			for _, src := range r.AttrStrings(attr) {
				if strings.HasPrefix(src, "//") && !seen[typ+"\x00"+src] {
					seen[typ+"\x00"+src] = true
					collected[typ] = append(collected[typ], src)
				}
			}
		}
	}
	for _, typ := range collected {
		sort.Strings(typ)
	}
	if !seen["starlark\x00BUILD.bazel"] {
		if _, ok := fixtureOwned["BUILD.bazel"]; !ok {
			if _, ok := localSiblings["BUILD.bazel"]; !ok {
				collected["starlark"] = append(collected["starlark"], "BUILD.bazel")
				sort.Strings(collected["starlark"])
			}
		}
	}
	siblings := make([]string, 0, len(siblingSet))
	for s := range siblingSet {
		siblings = append(siblings, s)
	}
	sort.Strings(siblings)
	onlySelf := len(collected["markdown"]) == 0 && len(siblings) == 0 &&
		len(collected["toml"]) == 0 && len(collected["json"]) == 0 &&
		len(collected["starlark"]) == 1 && collected["starlark"][0] == "BUILD.bazel"
	if onlySelf && args.File == nil && !hasOtherGen {
		return plan
	}
	ownedElsewhere := func(typ string) bool {
		r, ok := existing["corpus_"+typ]
		return ok && r.Kind() != corpusKind
	}
	emit := func(typ, attr string, srcs []string) {
		if len(srcs) == 0 || ownedElsewhere(typ) {
			return
		}
		r := rule.NewRule(corpusKind, "corpus_"+typ)
		r.SetAttr(attr, srcs)
		r.SetAttr("tags", corpusTags(existing["corpus_"+typ]))
		if typ == "markdown" {
			if len(siblings) > 0 {
				r.SetAttr("markdown_siblings", siblings)
			}
		}
		plan.gen = append(plan.gen, r)
	}
	emit("markdown", "markdown_srcs", collected["markdown"])
	if len(collected["markdown"]) == 0 && len(siblings) > 0 && !ownedElsewhere("markdown") {
		r := rule.NewRule(corpusKind, "corpus_markdown")
		r.SetAttr("markdown_siblings", siblings)
		r.SetAttr("tags", corpusTags(existing["corpus_markdown"]))
		plan.gen = append(plan.gen, r)
	}
	emit("starlark", "starlark_srcs", collected["starlark"])
	emit("toml", "toml_srcs", collected["toml"])
	emit("json", "json_srcs", collected["json"])
	return plan
}

func corpusTags(existing *rule.Rule) []string {
	set := map[string]bool{corpusTag: true}
	if existing != nil && existing.Kind() == corpusKind {
		for _, tag := range existing.AttrStrings("tags") {
			set[tag] = true
		}
	}
	tags := make([]string, 0, len(set))
	for tag := range set {
		tags = append(tags, tag)
	}
	sort.Strings(tags)
	return tags
}

func skipCorpusFile(slash string) bool {
	base := path.Base(slash)
	return (strings.HasPrefix(slash, "paket.") && strings.HasSuffix(slash, ".bzl")) ||
		strings.HasSuffix(slash, ".lock") ||
		strings.HasPrefix(base, ".") ||
		strings.Contains(slash, ".local.")
}

func isStarlarkSource(base string) bool {
	return base == "BUILD.bazel" || strings.HasSuffix(base, ".BUILD.bazel") || base == "MODULE.bazel" || strings.HasSuffix(base, ".bzl")
}

func hasBuildFile(c *config.Config, rel string) bool {
	return common.Exists(c, path.Join(rel, "BUILD.bazel")) || common.Exists(c, path.Join(rel, "BUILD"))
}

func relativeTo(base, rel string) string {
	if base == "" {
		return rel
	}
	return strings.TrimPrefix(strings.TrimPrefix(rel, base), "/")
}

func bazelIgnored(root string) map[string]bool {
	ignored := map[string]bool{}
	data, err := os.ReadFile(filepath.Join(root, ".bazelignore"))
	if err != nil {
		return ignored
	}
	for _, line := range strings.Split(string(data), "\n") {
		line = strings.TrimSpace(line)
		if line != "" && !strings.HasPrefix(line, "#") {
			ignored[path.Clean(line)] = true
		}
	}
	return ignored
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
		if globSegmentsMatch(strings.Split(pattern, "/"), strings.Split(target, "/")) {
			return true
		}
	}
	return false
}

func globSegmentsMatch(pattern, segments []string) bool {
	if len(pattern) == 0 {
		return len(segments) == 0
	}
	if pattern[0] == "**" {
		for i := 0; i <= len(segments); i++ {
			if globSegmentsMatch(pattern[1:], segments[i:]) {
				return true
			}
		}
		return false
	}
	if len(segments) == 0 {
		return false
	}
	ok, err := path.Match(pattern[0], segments[0])
	return err == nil && ok && globSegmentsMatch(pattern[1:], segments[1:])
}

func starlarkSrcs(pkgDir string) *starlarkOwner {
	owner := &starlarkOwner{files: map[string]bool{}}
	for _, name := range []string{"BUILD.bazel", "BUILD"} {
		file, err := rule.LoadFile(filepath.Join(pkgDir, name), "")
		if err != nil {
			continue
		}
		for _, r := range file.Rules {
			if srcs := r.Attr("starlark_srcs"); srcs != nil {
				owner.add(srcs)
			}
		}
	}
	return owner
}

func excludedStarlark(args language.GenerateArgs) []string {
	var labels []string
	var ignored map[string]bool
	packages := map[string]string{".": "."}
	var packageOf func(dir string) string
	packageOf = func(dir string) string {
		if pkg, ok := packages[dir]; ok {
			return pkg
		}
		pkg := dir
		if !hasBuildFile(args.Config, path.Join(args.Rel, dir)) {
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
			ignored = bazelIgnored(args.Config.RepoRoot)
		}
		_ = common.WalkDir(args.Config, top, func(name string, entry fs.DirEntry, err error) error {
			if err != nil {
				return nil
			}
			slash := path.Join(filepath.ToSlash(topLocal), relativeTo(top, name))
			if entry.IsDir() {
				base := entry.Name()
				if strings.HasPrefix(base, ".") || strings.HasPrefix(base, "bazel-") || base == "node_modules" || ignored[path.Join(args.Rel, slash)] {
					return fs.SkipDir
				}
				return nil
			}
			if skipCorpusFile(slash) || !isStarlarkSource(path.Base(slash)) {
				return nil
			}
			pkg := packageOf(path.Dir(slash))
			if pkg == "." {
				return nil
			}
			target := strings.TrimPrefix(slash, pkg+"/")
			if foreign, _ := foreignCorpusFiles(args.Config, path.Join(args.Rel, pkg)); foreign[target] {
				return nil
			}
			if owned[pkg] == nil {
				owned[pkg] = starlarkSrcs(filepath.Join(args.Dir, filepath.FromSlash(pkg)))
			}
			if owned[pkg].owns(target) {
				return nil
			}
			labels = append(labels, "//"+path.Join(args.Rel, pkg)+":"+target)
			return nil
		})
	}
	return labels
}

var (
	foreignCorpusMu  sync.Mutex
	foreignCorpusIdx = map[string]map[string]map[string]bool{}
)

func foreignCorpusFiles(c *config.Config, rel string) (map[string]bool, error) {
	if c == nil || c.RepoRoot == "" {
		return nil, nil
	}
	foreignCorpusMu.Lock()
	defer foreignCorpusMu.Unlock()
	index, ok := foreignCorpusIdx[c.RepoRoot]
	if !ok {
		var err error
		index, err = indexForeignCorpus(c)
		if err != nil {
			return nil, err
		}
		foreignCorpusIdx[c.RepoRoot] = index
	}
	return index[rel], nil
}

func indexForeignCorpus(c *config.Config) (map[string]map[string]bool, error) {
	index := map[string]map[string]bool{}
	err := common.WalkDir(c, "", func(rel string, entry fs.DirEntry, err error) error {
		name := filepath.Join(c.RepoRoot, filepath.FromSlash(rel))
		if err != nil {
			if errors.Is(err, fs.ErrNotExist) {
				return nil
			}
			return fmt.Errorf("rust: cannot index corpus rules under %s: %w", name, err)
		}
		base := entry.Name()
		if entry.IsDir() {
			if rel != "" && (strings.HasPrefix(base, ".") || strings.HasPrefix(base, "bazel-") || base == "node_modules") {
				return fs.SkipDir
			}
			return nil
		}
		if base != "BUILD.bazel" && base != "BUILD" {
			return nil
		}
		data, err := os.ReadFile(name)
		if err != nil {
			return fmt.Errorf("rust: cannot read %s: %w", name, err)
		}
		if !bytes.Contains(data, []byte("_corpus(")) && !bytes.Contains(data, []byte("\"corpus_")) {
			return nil
		}
		file, err := rule.LoadData(name, "", data)
		if err != nil {
			return nil
		}
		for _, r := range file.Rules {
			if r.Kind() == corpusKind {
				if !isGeneratedCorpusName(r.Name()) {
					continue
				}
			} else if !strings.HasSuffix(r.Kind(), "_corpus") {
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
	return index, err
}
