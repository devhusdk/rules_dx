package thrift

import (
	"path"
	"regexp"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	languageName = "thrift"
	LibraryKind  = "thrift_library"
)

var SupportedExts = []string{".thrift"}

var include = regexp.MustCompile(common.QuotedString + `|\binclude\s*(?:"([^"\n]+)"|'([^'\n]+)')`)

func ParseImports(content []byte) []string {
	return common.ParseIDLStatements(content, include, true)
}

var (
	javaNamespace = regexp.MustCompile(common.QuotedString + `|\bnamespace\s+(java|\*)\s+([\w.]+)`)
	definition    = regexp.MustCompile(common.QuotedString + `|\b(struct|union|exception|enum|service)\s+(\w+)`)
)

func generated(source common.IDLSource) common.GeneratedNames {
	content := common.StripIDLComments(source.Content, true)
	stem := path.Base(source.Stem())
	names := common.GeneratedNames{Headers: []string{stem + "_types.h", stem + "_constants.h"}}
	pkg := ""
	for _, m := range javaNamespace.FindAllSubmatch(content, -1) {
		if len(m[2]) > 0 && (pkg == "" || string(m[1]) == "java") {
			pkg = string(m[2])
		}
	}
	if pkg != "" {
		names.Java = append(names.Java, pkg)
	}
	for _, m := range definition.FindAllSubmatch(content, -1) {
		if len(m[2]) == 0 {
			continue
		}
		if pkg != "" {
			names.Java = append(names.Java, pkg+"."+string(m[2]))
		}
		if string(m[1]) == "service" {
			names.Headers = append(names.Headers, string(m[2])+".h")
		}
	}
	return names
}

func NewLanguage() language.Language {
	return common.NewIDLLanguage(common.IDLSpec{
		Name:        languageName,
		NameSuffix:  "_thrift",
		Kind:        LibraryKind,
		Defs:        "thrift:defs.bzl",
		Exts:        SupportedExts,
		StdPrefix:   "",
		Bindings:    common.IDLBindings("thrift", true),
		AbsoluteDep: false,
		Generated:   generated,
		RustRuntime: "thrift",
		RustModule:  func(stem string) string { return stem },
	}, ParseImports, "add a thrift_library that owns that file or an exact # gazelle:resolve thrift mapping")
}

func init() { common.RegisterLanguage(NewLanguage) }
