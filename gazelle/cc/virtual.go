package cc

import (
	"path"
	"path/filepath"
	"regexp"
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
	folderName         = "cc_implementation_folder"
	includeDir         = "include"
	cppTag             = "c++"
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

const stripIncludePrefix = "strip_include_prefix"

func setIncludeRoot(file *rule.File, rel string, r *rule.Rule) {
	root := includeRoot(rel)
	if root == "" || r.Attr("hdrs") == nil || common.ExistingRule(file, r.Kind(), r.Name()) != nil {
		return
	}
	r.SetAttr(stripIncludePrefix, root)
}

func includeRoot(rel string) string {
	parts := strings.Split(rel, "/")
	at := slices.Index(parts, includeDir)
	if at < 0 {
		return ""
	}
	return "/" + path.Join(parts[:at+1]...)
}

var cppDeclarationRe = regexp.MustCompile(`(?m)^\s*(namespace(\s+[\w:]+)?\s*\{|template\s*<|class\s+\w+(\s+final)?\s*(\{|:[^;]*$))`)

func setHeaderLanguage(r *rule.Rule, parsed lexCache, contents map[string][]byte) {
	if r.Attr("srcs") != nil {
		return
	}
	for _, header := range r.AttrStrings("hdrs") {
		if path.Ext(header) == ".h" && cppDeclarationRe.Match(unconditional(parsed.get(contents[header]).code)) {
			r.SetAttr("tags", []string{cppTag})
			return
		}
	}
}

func (l *ccLang) implementedHeaders(r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if f == nil || r.Kind() != LibraryKind && r.Kind() != QtLibraryKind {
		return nil
	}
	var specs []resolve.ImportSpec
	var includes []string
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
		folder := path.Base(path.Dir(path.Join(f.Pkg, src)))
		for _, include := range slices.Concat(source.quoted, source.systemPaths()) {
			includes = append(includes, include)
			if stem(include) == stem(src) {
				specs = append(specs, resolve.ImportSpec{Lang: implementationName, Imp: include})
			}
			if path.Base(path.Dir(include)) == folder {
				specs = append(specs, resolve.ImportSpec{Lang: folderName, Imp: include})
			}
		}
	}
	l.sourceIncludes[label.New("", f.Pkg, r.Name())] = includes
	return specs
}

func stem(file string) string {
	return strings.TrimSuffix(path.Base(file), path.Ext(file))
}

func implementation(c *config.Config, ix *resolve.RuleIndex, include string) (label.Label, bool) {
	for _, lang := range []string{implementationName, folderName} {
		matches := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: lang, Imp: include}, languageName)
		if len(matches) > 0 {
			return matches[0].Label, len(matches) == 1
		}
	}
	return label.NoLabel, false
}

func declares(c *config.Config, ix *resolve.RuleIndex, library label.Label, include string) bool {
	matches := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: include}, languageName)
	return slices.ContainsFunc(matches, func(match resolve.FindResult) bool { return match.Label == library })
}

func (l *ccLang) implementations(c *config.Config, ix *resolve.RuleIndex, includes []string, from label.Label) []string {
	var found []string
	seen := map[label.Label]bool{label.New("", from.Pkg, from.Name): true}
	pending := slices.Clone(includes)
	for i := 0; i < len(pending); i++ {
		library, ok := implementation(c, ix, pending[i])
		key := label.New("", library.Pkg, library.Name)
		if !ok || seen[key] {
			continue
		}
		seen[key] = true
		if !declares(c, ix, library, pending[i]) {
			found = append(found, library.Rel(from.Repo, from.Pkg).String())
		}
		pending = append(pending, l.sourceIncludes[key]...)
	}
	return found
}
