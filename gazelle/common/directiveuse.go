package common

import (
	"cmp"
	"io/fs"
	"iter"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"sync/atomic"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const directiveUseKey = "dx_directive_use"

type DirectiveLine struct {
	Path      string
	Line      int
	Directive rule.Directive
	Langs     []string
	pkg       string
	used      atomic.Bool

	AffectsTargets bool
	dependsOnPath  string
}

func (d *DirectiveLine) MarkUsed() { d.used.Store(true) }

func (d *DirectiveLine) Used() bool { return d.used.Load() }

type exactOverride struct {
	imp  resolve.ImportSpec
	lang string
}

type regexpOverride struct {
	exactOverride
	pattern *regexp.Regexp
	target  label.Label
	line    *DirectiveLine
}

type exactLine struct {
	lang   string
	target label.Label
	line   *DirectiveLine
}

type directiveLayer struct {
	rel        string
	parent     *directiveLayer
	updateOnly bool
	moduleSrcs bool
	lines      []*DirectiveLine
	exact      map[exactOverride]*DirectiveLine
	exactLines []exactLine
	regexps    []regexpOverride
}

func (l *directiveLayer) visible() iter.Seq[*DirectiveLine] {
	return func(yield func(*DirectiveLine) bool) {
		for layer := l; layer != nil; layer = layer.parent {
			for _, line := range layer.lines {
				if !yield(line) {
					return
				}
			}
		}
	}
}

func (l *directiveLayer) override(imp resolve.ImportSpec, lang string) *DirectiveLine {
	for layer := l; layer != nil; layer = layer.parent {
		if line, ok := layer.exact[exactOverride{imp, lang}]; ok {
			return line
		}
	}
	for layer := l; layer != nil; layer = layer.parent {
		for _, o := range slices.Backward(layer.regexps) {
			if o.imp.Lang == imp.Lang && o.pattern.MatchString(imp.Imp) && (o.lang == "" || o.lang == lang) {
				return o.line
			}
		}
	}
	return nil
}

func FindRuleWithOverride(c *config.Config, imp resolve.ImportSpec, lang string) (label.Label, bool) {
	found, ok := resolve.FindRuleWithOverride(c, imp, lang)
	if ok {
		if line := As[*directiveLayer](c.Exts[directiveUseKey]).override(imp, lang); line != nil {
			line.MarkUsed()
		}
	}
	return found, ok
}

func UseRegexpsTo(c *config.Config, lang string, reaches func(label.Label) bool) {
	for layer := As[*directiveLayer](c.Exts[directiveUseKey]); layer != nil; layer = layer.parent {
		for _, o := range layer.regexps {
			if o.imp.Lang == lang && reaches(o.target) {
				o.line.MarkUsed()
			}
		}
	}
}

func UseExactLinesTo(c *config.Config, lang string, reaches func(label.Label) bool) {
	for layer := As[*directiveLayer](c.Exts[directiveUseKey]); layer != nil; layer = layer.parent {
		for _, o := range layer.exactLines {
			if o.lang == lang && reaches(o.target) {
				o.line.MarkUsed()
			}
		}
	}
}

func configureDirectives(c *config.Config, rel string, f *rule.File) *directiveLayer {
	parent := As[*directiveLayer](c.Exts[directiveUseKey])
	if parent != nil && parent.rel == rel {
		return parent
	}
	layer := &directiveLayer{rel: rel, parent: parent, exact: map[exactOverride]*DirectiveLine{}}
	if parent != nil {
		layer.updateOnly, layer.moduleSrcs = parent.updateOnly, parent.moduleSrcs
	}
	c.Exts[directiveUseKey] = layer
	if f == nil {
		return layer
	}
	numbers := directiveLineNumbers(c, f)
	for i, d := range f.Directives {
		line := &DirectiveLine{Path: path.Join(rel, filepath.Base(f.Path)), Directive: d, pkg: rel}
		if i < len(numbers) && numbers[i].directive == d {
			line.Line = numbers[i].line
		}
		switch d.Key {
		case "generation_mode":
			layer.updateOnly = d.Value == "update_only"
			continue
		case "dx_module_srcs":
			if on, err := ParseBoolDirective(d.Value); err == nil {
				layer.moduleSrcs = on
			}
			continue
		case "resolve", "resolve_regexp":
			layer.addOverride(line)
		case "exclude":
			line.dependsOnPath = path.Join(rel, d.Value)
			if strings.ContainsAny(line.dependsOnPath, `*?[{\`) || !fs.ValidPath(line.dependsOnPath) {
				line.MarkUsed()
			}
		case "ignore":
			line.dependsOnPath = path.Join(".", rel)
		default:
			continue
		}
		layer.lines = append(layer.lines, line)
	}
	return layer
}

func (l *directiveLayer) addOverride(line *DirectiveLine) {
	parts := strings.Fields(line.Directive.Value)
	if len(parts) != 3 && len(parts) != 4 {
		line.MarkUsed()
		return
	}
	last := len(parts) - 1
	line.Langs = parts[:last-1]
	key := exactOverride{imp: resolve.ImportSpec{Lang: parts[0], Imp: parts[last-1]}}
	if len(parts) == 4 {
		key.lang = parts[1]
	}
	target, err := label.Parse(parts[last])
	if err != nil {
		line.MarkUsed()
		return
	}
	if line.Directive.Key == "resolve" {
		key.lang = cmp.Or(key.lang, parts[0])
		l.exact[key] = line
		l.exactLines = append(l.exactLines, exactLine{key.imp.Lang, target.Abs("", line.pkg), line})
		return
	}
	pattern, err := regexp.Compile(key.imp.Imp)
	if err != nil {
		line.MarkUsed()
		return
	}
	l.regexps = append(l.regexps, regexpOverride{key, pattern, target.Abs("", line.pkg), line})
}

type numberedDirective struct {
	directive rule.Directive
	line      int
}

func directiveLineNumbers(c *config.Config, f *rule.File) []numberedDirective {
	var numbered []numberedDirective
	if f.File == nil {
		return nil
	}
	for _, stmt := range f.File.Stmt {
		for _, comment := range slices.Concat(stmt.Comment().Before, stmt.Comment().After) {
			alone := &build.CommentBlock{Before: []build.Comment{comment}}
			for _, d := range rule.ParseDirectives(&build.File{Stmt: []build.Expr{alone}}) {
				if d.Key != "directive_file" {
					numbered = append(numbered, numberedDirective{d, comment.Start.Line})
					continue
				}
				loaded, err := rule.ParseDirectivesFromFile(filepath.Join(absPath(c, f.Pkg), filepath.FromSlash(d.Value)))
				if err != nil {
					return nil
				}
				for _, external := range loaded {
					numbered = append(numbered, numberedDirective{directive: external})
				}
			}
		}
	}
	return numbered
}

func TrackDirectives(c *config.Config, rel string, f *rule.File) (own []*DirectiveLine, visible iter.Seq[*DirectiveLine]) {
	layer := configureDirectives(c, rel, f)
	ConfigureExcludes(c, rel, f)
	entries, err := readDir(c, rel)
	if err != nil || layer.updateOnly {
		for line := range layer.visible() {
			if line.Directive.Key == "exclude" {
				line.MarkUsed()
			}
		}
	}
	for _, e := range entries {
		Excluded(c, path.Join(rel, e.Name()))
	}
	if f != nil {
		for _, r := range f.Rules {
			for _, name := range declaredOutputs(r) {
				Excluded(c, path.Join(rel, name))
			}
		}
	}
	for _, line := range layer.lines {
		if line.Directive.Key == "ignore" && (layer.moduleSrcs || ignoreHides(c, rel, f)) {
			line.MarkUsed()
		}
	}
	return layer.lines, layer.visible()
}

func ignoreHides(c *config.Config, rel string, f *rule.File) bool {
	if slices.ContainsFunc(f.Rules, func(r *rule.Rule) bool { return len(declaredOutputs(r)) > 0 || managedKind(c, r.Kind()) }) {
		return true
	}
	hides := false
	err := WalkDir(c, rel, func(name string, d fs.DirEntry, err error) error {
		switch {
		case err != nil:
			return err
		case d.IsDir():
			if name != rel && HasBuildFile(c, name) {
				return fs.SkipDir
			}
			return nil
		case slices.Contains(c.ValidBuildFileNames, d.Name()), path.Ext(name) == ".bzl":
			return nil
		}
		hides = true
		return fs.SkipAll
	})
	return hides || err != nil
}

func managedKind(c *config.Config, kind string) bool {
	if wrapped, ok := c.AliasMap[kind]; ok {
		kind = wrapped
	}
	for original := range registeredKinds() {
		if original == kind || mappedKind(c.KindMap, original) == kind {
			return true
		}
	}
	return false
}

func ManagedKinds(c *config.Config, f *rule.File) map[string]bool {
	if f == nil {
		return nil
	}
	original := writtenKinds(c, registeredKinds())
	managed := map[string]bool{}
	for _, r := range f.Rules {
		kind := r.Kind()
		if _, foreign := foreignKind(c, f, kind); foreign {
			continue
		}
		if wrapped, aliased := c.AliasMap[kind]; aliased {
			kind = wrapped
		}
		if name, ok := original[kind]; ok {
			managed[name] = true
		}
	}
	return managed
}

type UnusedDirective struct {
	Path           string `json:"path"`
	Line           int    `json:"line"`
	Directive      string `json:"directive"`
	DependsOnPath  string `json:"depends_on_path,omitempty"`
	AffectsTargets bool   `json:"affects_targets,omitempty"`
}

func (r *ManifestRecorder) WholeRepo() bool {
	return slices.ContainsFunc(r.Scopes, func(s ScopeElement) bool { return s.Recursive && slices.Contains(s.Dirs, "") })
}

func (r *ManifestRecorder) unusedDirectives() []UnusedDirective {
	unused := []UnusedDirective{}
	for _, line := range r.Directives {
		if line.Line == 0 || line.Used() || r.leavesOutBelow(line.pkg) {
			continue
		}
		unused = append(unused, UnusedDirective{
			Path:           line.Path,
			Line:           line.Line,
			Directive:      strings.TrimSpace("# gazelle:" + line.Directive.Key + " " + line.Directive.Value),
			DependsOnPath:  line.dependsOnPath,
			AffectsTargets: line.AffectsTargets,
		})
	}
	slices.SortFunc(unused, func(a, b UnusedDirective) int {
		return cmp.Or(strings.Compare(a.Path, b.Path), cmp.Compare(a.Line, b.Line))
	})
	return unused
}

func (r *ManifestRecorder) leavesOutBelow(pkg string) bool {
	return slices.ContainsFunc(r.Scopes, func(s ScopeElement) bool {
		return slices.ContainsFunc(s.Excluded, func(dir string) bool {
			return pkg == "" || dir == pkg || strings.HasPrefix(dir, pkg+"/")
		})
	})
}
