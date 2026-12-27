package cc

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	implementationName = "cc_implementation"
	includeDir         = "include"
)

func under(dir, file string) (string, bool) {
	if dir == "" || dir == "." {
		return file, true
	}
	return strings.CutPrefix(file, strings.TrimSuffix(dir, "/")+"/")
}

func includePaths(pkg string, r *rule.Rule, headers []string) []string {
	strip, prefix := r.AttrString("strip_include_prefix"), strings.TrimPrefix(r.AttrString("include_prefix"), "/")
	stripped := strip != "" || prefix != ""
	if absolute, ok := strings.CutPrefix(strip, "/"); ok {
		strip = strings.TrimPrefix(absolute, "/")
	} else {
		strip = path.Join(pkg, strip)
	}
	var paths []string
	for _, header := range headers {
		file := path.Join(pkg, header)
		if rest, ok := under(strip, file); ok && stripped {
			paths = append(paths, path.Join(prefix, rest))
		}
		for _, dir := range r.AttrStrings("includes") {
			if rest, ok := under(path.Join(pkg, dir), file); ok {
				paths = append(paths, rest)
			}
		}
	}
	return paths
}

func setIncludeRoot(file *rule.File, rel string, r *rule.Rule) {
	parts := strings.Split(rel, "/")
	at := slices.Index(parts, includeDir)
	if at < 0 || r.Attr("hdrs") == nil || common.ExistingRule(file, r.Kind(), r.Name()) != nil {
		return
	}
	r.SetAttr("strip_include_prefix", "/"+path.Join(parts[:at+1]...))
}

func (l *ccLang) implementedHeaders(r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if f == nil || r.Kind() != LibraryKind && r.Kind() != QtLibraryKind {
		return nil
	}
	var specs []resolve.ImportSpec
	parsed := lexCache{}
	for _, src := range common.LocalSources(f, r, "srcs") {
		if !IsSource(src) {
			continue
		}
		content, err := common.ReadOptional(filepath.Join(filepath.Dir(f.Path), filepath.FromSlash(src)))
		if err != nil {
			l.FailRead(f.Pkg, src, err)
		}
		source := parsed.get(content)
		for _, include := range slices.Concat(source.quoted, source.systemPaths()) {
			if stem(include) == stem(src) {
				specs = append(specs, resolve.ImportSpec{Lang: implementationName, Imp: include})
			}
		}
	}
	return specs
}

func stem(file string) string {
	return strings.TrimSuffix(path.Base(file), path.Ext(file))
}

func implementations(c *config.Config, ix *resolve.RuleIndex, includes []string, from label.Label) []string {
	var found []string
	for _, include := range includes {
		matches := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: implementationName, Imp: include}, languageName)
		if len(matches) == 1 && !matches[0].IsSelfImport(from) {
			found = append(found, matches[0].Label.Rel(from.Repo, from.Pkg).String())
		}
	}
	return found
}
