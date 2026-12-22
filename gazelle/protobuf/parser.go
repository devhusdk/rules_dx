package protobuf

import (
	"cmp"
	"maps"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

var statement = regexp.MustCompile(common.QuotedString +
	`|\bimport\s*(?:(?:public|weak|option)\b\s*)?(` + common.QuotedString + `)\s*;` +
	`|\b(service)\s+[A-Za-z_][A-Za-z0-9_]*\s*\{` +
	`|\bpackage\s+([A-Za-z0-9_.]+)\s*;` +
	`|\boption\s+(go_package|java_package|csharp_namespace)\s*=\s*(` + common.QuotedString + `)\s*;`)

type File struct {
	Imports         []string
	HasService      bool
	GoImportPath    string
	JavaPackage     string
	CSharpNamespace string
}

func Parse(content []byte) File {
	imports := make(map[string]bool)
	options := make(map[string]string)
	var file File
	var pkg string
	for _, m := range statement.FindAllStringSubmatch(string(common.StripIDLComments(content, false)), -1) {
		switch {
		case m[1] != "":
			imports[unquote(m[1])] = true
		case m[2] != "":
			file.HasService = true
		case m[3] != "":
			pkg = cmp.Or(pkg, m[3])
		case m[4] != "":
			options[m[4]] = unquote(m[5])
		}
	}
	option := func(name, fallback string) string {
		if value, ok := options[name]; ok {
			return value
		}
		return fallback
	}
	file.Imports = slices.Sorted(maps.Keys(imports))
	file.GoImportPath, _, _ = strings.Cut(options["go_package"], ";")
	file.JavaPackage = option("java_package", pkg)
	file.CSharpNamespace = option("csharp_namespace", pascalPackage(pkg))
	return file
}

func unquote(literal string) string { return literal[1 : len(literal)-1] }

type fileCache map[string]File

func (c fileCache) get(path string) File {
	file, ok := c[path]
	if !ok {
		if content, err := common.ReadSource(path); err == nil {
			file = Parse(content)
		}
		c[path] = file
	}
	return file
}

func (c fileCache) library(dir string, lib *rule.Rule) File {
	var all File
	for _, src := range lib.AttrStrings("srcs") {
		file := c.get(filepath.Join(dir, src))
		all.HasService = all.HasService || file.HasService
		all.GoImportPath = cmp.Or(all.GoImportPath, file.GoImportPath)
	}
	return all
}
