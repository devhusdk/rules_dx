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

var importLine = regexp.MustCompile(`(?m)^\s*import\s+(?:public\s+|weak\s+)?(?:"([^"\n]+)"|'([^'\n]+)')\s*;`)

var comments = regexp.MustCompile(`(?s)/\*.*?\*/|//[^\n]*`)

var (
	serviceDecl     = regexp.MustCompile(`(?m)^\s*service\s+[A-Za-z_][A-Za-z0-9_]*\s*\{`)
	protoPackage    = regexp.MustCompile(`(?m)^\s*package\s+([A-Za-z0-9_.]+)\s*;`)
	goPackage       = stringOption("go_package")
	javaPackage     = stringOption("java_package")
	csharpNamespace = stringOption("csharp_namespace")
)

func stringOption(name string) *regexp.Regexp {
	return regexp.MustCompile(`(?m)^\s*option\s+` + name + `\s*=\s*(?:"([^"\n]*)"|'([^'\n]*)')\s*;`)
}

type File struct {
	Imports         []string
	HasService      bool
	GoImportPath    string
	JavaPackage     string
	CSharpNamespace string
}

func Parse(content []byte) File {
	code := stripComments(content)
	imports := make(map[string]bool)
	for _, m := range importLine.FindAllSubmatch(code, -1) {
		imports[string(m[1])+string(m[2])] = true
	}
	var pkg string
	if m := protoPackage.FindSubmatch(code); m != nil {
		pkg = string(m[1])
	}
	option := func(re *regexp.Regexp, fallback string) string {
		if m := re.FindSubmatch(code); m != nil {
			return string(m[1]) + string(m[2])
		}
		return fallback
	}
	goPath, _, _ := strings.Cut(option(goPackage, ""), ";")
	return File{
		Imports:         slices.Sorted(maps.Keys(imports)),
		HasService:      serviceDecl.Match(code),
		GoImportPath:    goPath,
		JavaPackage:     option(javaPackage, pkg),
		CSharpNamespace: option(csharpNamespace, pascalPackage(pkg)),
	}
}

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

func (c fileCache) library(dir string, lib *rule.Rule) File {
	var all File
	for _, src := range lib.AttrStrings("srcs") {
		file := c[filepath.Join(dir, src)]
		all.HasService = all.HasService || file.HasService
		all.GoImportPath = cmp.Or(all.GoImportPath, file.GoImportPath)
	}
	return all
}

func stripComments(content []byte) []byte {
	return comments.ReplaceAllFunc(content, func(m []byte) []byte {
		out := make([]byte, len(m))
		for i, b := range m {
			if b == '\n' {
				out[i] = b
			} else {
				out[i] = ' '
			}
		}
		return out
	})
}
