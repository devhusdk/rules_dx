package common

import (
	"fmt"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const (
	JavaPluginKind = "java_plugin"

	annotationProcessorService = "javax.annotation.processing.Processor"
	processorBundle            = "annotationProcessor"
	testProcessorBundle        = "testAnnotationProcessor"
	processorPath              = "annotation_processors"
	testProcessorPath          = "test_annotation_processors"
	pluginsAttr                = "plugins"
	ComposePlugin              = "@rules_dx//kotlin:compose"
)

func (m *mavenManifest) processorsAt(dir string, test bool) []string {
	bundle := processorBundle
	if test {
		bundle = testProcessorBundle
	}
	return m.bundles[bundle+bundleSuffix(dir)]
}

func (m *mavenManifest) processorDir(dir string) (string, bool) {
	for {
		suffix := bundleSuffix(dir)
		_, main := m.bundles[processorBundle+suffix]
		_, test := m.bundles[testProcessorBundle+suffix]
		if main || test {
			return dir, true
		}
		if dir == "" {
			return "", false
		}
		dir = parentDir(dir)
	}
}

func (m *mavenManifest) lacksProcessor(target string) bool { return len(m.processors[target]) == 0 }

func processorPathName(test bool) string {
	if test {
		return testProcessorPath
	}
	return processorPath
}

type mavenView struct {
	src      externalSource
	manifest *mavenManifest
	base     string
	dir      string
}

func mavenViews(c *config.Config, rel string) []mavenView {
	order, _, _ := lookupSources(c, "maven")
	var out []mavenView
	for _, src := range slices.Concat(order.groups...) {
		manifest, ok := src.Manifest.(*mavenManifest)
		if !ok {
			continue
		}
		base := parentDir(src.Path)
		if dir, within := dirWithin(base, rel); within {
			out = append(out, mavenView{src: src, manifest: manifest, base: base, dir: dir})
		}
	}
	return out
}

func (v mavenView) labels(targets []string) []string {
	labels, _ := v.src.imported(v.manifest.labels(v.src.Repo, "", targets), "")
	out := make([]string, 0, len(labels))
	for _, l := range labels {
		out = append(out, l.String())
	}
	return out
}

func processorPlugins(c *config.Config, rel string, test bool) []string {
	var out []string
	for _, v := range mavenViews(c, rel) {
		dir, found := v.manifest.processorDir(v.dir)
		if !found {
			continue
		}
		var plugins []string
		bare := false
		for _, target := range v.manifest.processorsAt(dir, test) {
			bare = bare || v.manifest.lacksProcessor(target)
			for _, class := range v.manifest.processors[target] {
				plugins = append(plugins, target+"__java_plugin__"+mavenEscape(class))
			}
		}
		out = append(out, v.labels(plugins)...)
		if bare {
			pkg := path.Join(v.base, dir)
			if pkg == rel {
				out = append(out, ":"+processorPathName(test))
			} else {
				out = append(out, label.New("", pkg, processorPathName(test)).String())
			}
		}
	}
	return UnionStrings(out, nil)
}

func onlyProcessorPlugins(c *config.Config, rel string, value build.Expr) bool {
	list, literal := value.(*build.ListExpr)
	if !literal {
		return false
	}
	known := slices.Concat([]string{ComposePlugin}, processorPlugins(c, rel, false), processorPlugins(c, rel, true))
	return !slices.ContainsFunc(list.List, func(item build.Expr) bool {
		text, plain := item.(*build.StringExpr)
		return !plain || !slices.Contains(known, text.Value)
	})
}

func ComposePlugins(imports []string) []string {
	if slices.ContainsFunc(imports, func(name string) bool {
		return strings.HasPrefix(name, "androidx.compose.") || strings.HasPrefix(name, "androidx.activity.compose.")
	}) {
		return []string{ComposePlugin}
	}
	return nil
}

func namesCompose(label string) bool { return strings.Contains(label, "compose") }

func noticeComposeWithoutPlugin(args language.GenerateArgs, r *rule.Rule) {
	buildFile := BuildFilePath(args.Config, args.Rel)
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
		"%s %q in %s imports Compose and lists its own plugins; add %s to plugins unless one of them is the Compose compiler plugin",
		r.Kind(), r.Name(), buildFile, ComposePlugin,
	)})
}

func addPlugins(args language.GenerateArgs, r *rule.Rule, test bool, fromSources []string) {
	processors := processorPlugins(args.Config, args.Rel, test)
	old := writtenRule(args, r)
	if old != nil && old.Attr(pluginsAttr) != nil && !onlyProcessorPlugins(args.Config, args.Rel, old.Attr(pluginsAttr)) {
		if slices.Contains(fromSources, ComposePlugin) && !slices.ContainsFunc(old.AttrStrings(pluginsAttr), namesCompose) {
			noticeComposeWithoutPlugin(args, r)
		}
		fromSources = nil
	}
	labels := slices.Concat(processors, fromSources)
	if len(labels) == 0 {
		return
	}
	var written []string
	if old != nil {
		written = old.AttrStrings(pluginsAttr)
	}
	added := slices.DeleteFunc(slices.Clone(labels), func(l string) bool { return slices.Contains(written, l) })
	if len(added) == 0 {
		return
	}
	if old == nil || old.Attr(pluginsAttr) == nil {
		r.SetAttr(pluginsAttr, labels)
	} else {
		list, literal := old.Attr(pluginsAttr).(*build.ListExpr)
		if !literal || old.ShouldKeep() || KeptAttr(old, pluginsAttr) {
			return
		}
		for _, l := range added {
			list.List = append(list.List, rule.ExprFromValue(l))
		}
		old.SetAttr(pluginsAttr, list)
	}
	buildFile := BuildFilePath(args.Config, args.Rel)
	var reasons []string
	if slices.ContainsFunc(added, func(l string) bool { return slices.Contains(processors, l) }) {
		reasons = append(reasons, fmt.Sprintf("the %s and %s bundles of the version catalog", processorBundle, testProcessorBundle))
	}
	if slices.Contains(added, ComposePlugin) {
		reasons = append(reasons, "its Compose imports")
	}
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf(
		"%s %q in %s: added %s to plugins from %s",
		r.Kind(), r.Name(), buildFile, strings.Join(added, ", "), strings.Join(reasons, " and "),
	)})
}

func FinishProcessorPaths(args language.GenerateArgs) language.GenerateResult {
	var result language.GenerateResult
	for _, test := range []bool{false, true} {
		var deps []string
		for _, v := range mavenViews(args.Config, args.Rel) {
			targets := slices.DeleteFunc(slices.Clone(v.manifest.processorsAt(v.dir, test)), func(target string) bool { return !v.manifest.lacksProcessor(target) })
			deps = append(deps, v.labels(targets)...)
		}
		name := processorPathName(test)
		old := ExistingRule(args.File, JavaPluginKind, name)
		switch {
		case len(deps) > 0:
			r := rule.NewRule(JavaPluginKind, name)
			r.SetAttr("deps", UnionStrings(deps, nil))
			r.SetAttr("visibility", []string{"//visibility:public"})
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, nil)
		case old != nil && old.Attr("processor_class") == nil && !old.ShouldKeep():
			result.Empty = append(result.Empty, rule.NewRule(JavaPluginKind, name))
		}
	}
	return result
}
