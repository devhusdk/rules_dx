package common

import (
	"bytes"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
)

func TSConfigCovers(c *config.Config, dir, name, file string) (bool, error) {
	doc, err := readTSConfig(c, filepath.Join(c.RepoRoot, filepath.FromSlash(dir), name))
	if err != nil {
		return false, err
	}
	rel := strings.TrimPrefix(file, dir+"/")
	if slices.Contains(cleanedEntries(doc.files), rel) {
		return true, nil
	}
	matches := func(pattern string) bool { return matchesTSPattern(pattern, rel) }
	if doc.include == nil {
		return doc.files == nil && !slices.ContainsFunc(cleanedEntries(doc.exclude), matches), nil
	}
	return slices.ContainsFunc(cleanedEntries(doc.include), matches) && !slices.ContainsFunc(cleanedEntries(doc.exclude), matches), nil
}

func cleanedEntries(entries []string) []string {
	out := make([]string, 0, len(entries))
	for _, entry := range entries {
		out = append(out, path.Clean(entry))
	}
	return out
}

var tsWildcards = strings.NewReplacer(`\*\*/`, `(?:.*/)?`, `\*\*`, `.*`, `\*`, `[^/]*`, `\?`, `[^/]`)

func matchesTSPattern(pattern, file string) bool {
	if pattern == "." {
		return true
	}
	expr := "^" + tsWildcards.Replace(regexp.QuoteMeta(pattern)) + "(?:/.*)?$"
	return regexp.MustCompile(expr).MatchString(file)
}

func DeclaresGlobals(src []byte) bool {
	src = bytes.TrimPrefix(src, []byte("\xef\xbb\xbf"))
	tree, lang := parseJS(src)
	defer tree.Release()
	if tree.Root == nil {
		return false
	}
	script := true
	for _, node := range tree.Root.Children() {
		switch node.Type(lang) {
		case "import_statement", "export_statement", "import_alias":
			script = false
		case "ambient_declaration":
			for _, part := range node.Children() {
				if part.Type(lang) == "global" || part.Type(lang) == "module" && part.ChildByFieldName("name", lang) != nil && part.ChildByFieldName("name", lang).Type(lang) == "string" {
					return true
				}
			}
		}
	}
	return script
}

func TypesLabelsFor(c *config.Config, dir, spec string) []label.Label {
	if strings.HasPrefix(spec, ".") || strings.HasPrefix(spec, "/") {
		return nil
	}
	var out []label.Label
	for _, pkg := range []string{typesPackage(spec), NpmPackageName(spec)} {
		if l, found := NpmLabelFor(c, dir, pkg); found {
			out = append(out, l)
		}
	}
	return out
}
