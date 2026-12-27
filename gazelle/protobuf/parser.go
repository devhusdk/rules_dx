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
	`|\bimport\s*(?:(?:public|weak|(option))\b\s*)?(` + common.QuotedString + `)\s*;` +
	`|\b(service)\s+[A-Za-z_][A-Za-z0-9_]*\s*\{` +
	`|\bpackage\s+([A-Za-z0-9_.]+)\s*;` +
	`|\boption\s+(go_package|java_package|csharp_namespace)\s*=\s*(` + common.QuotedString + `)\s*;` +
	`|\b(edition)\s*=\s*` + common.QuotedString + `\s*;`)

type File struct {
	Imports         []string
	OptionImports   []string
	HasService      bool
	HasEdition      bool
	GoImportPath    string
	JavaPackage     string
	Java            JavaNames
	CSharpNamespace string
}

func Parse(content []byte) File {
	imports := make(map[string]bool)
	optionImports := make(map[string]bool)
	options := make(map[string]string)
	var file File
	var pkg string
	text := string(common.StripIDLComments(content, false))
	for _, m := range statement.FindAllStringSubmatch(text, -1) {
		switch {
		case m[1] != "":
			optionImports[unquote(m[2])] = true
		case m[2] != "":
			imports[unquote(m[2])] = true
		case m[3] != "":
			file.HasService = true
		case m[4] != "":
			pkg = cmp.Or(pkg, m[4])
		case m[5] != "":
			options[m[5]] = unquote(m[6])
		case m[7] != "":
			file.HasEdition = true
		}
	}
	option := func(name, fallback string) string {
		if value, ok := options[name]; ok {
			return value
		}
		return fallback
	}
	file.Imports = slices.Sorted(maps.Keys(imports))
	file.OptionImports = slices.Sorted(maps.Keys(optionImports))
	file.GoImportPath, _, _ = strings.Cut(options["go_package"], ";")
	file.JavaPackage = option("java_package", pkg)
	file.Java = parseJavaNames(text)
	file.CSharpNamespace = option("csharp_namespace", pascalPackage(pkg))
	return file
}

func unquote(literal string) string { return literal[1 : len(literal)-1] }

type fileCache map[string]File

func (c fileCache) get(path string) (File, error) {
	file, ok := c[path]
	if !ok {
		content, err := common.ReadOptional(path)
		if err != nil {
			return File{}, err
		}
		file = Parse(content)
		c[path] = file
	}
	return file, nil
}

func (c fileCache) has(path string) bool {
	_, ok := c[path]
	return ok
}

func (c fileCache) library(dir string, lib *rule.Rule) File {
	var all File
	for _, src := range lib.AttrStrings("srcs") {
		file := c[filepath.Join(dir, src)]
		all.OptionImports = common.UnionStrings(all.OptionImports, file.OptionImports)
		all.HasService = all.HasService || file.HasService
		all.HasEdition = all.HasEdition || file.HasEdition
		all.GoImportPath = cmp.Or(all.GoImportPath, file.GoImportPath)
	}
	return all
}
