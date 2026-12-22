package thrift

import (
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

func NewLanguage() language.Language {
	return common.NewIDLLanguage(common.IDLSpec{
		Name:        languageName,
		Kind:        LibraryKind,
		Defs:        "thrift:defs.bzl",
		Exts:        SupportedExts,
		StdPrefix:   "",
		Bindings:    common.IDLBindings("thrift", "library", false),
		AbsoluteDep: false,
	}, ParseImports, "add a thrift_library that owns that file or an exact # gazelle:resolve thrift mapping")
}

func init() { common.RegisterLanguage(NewLanguage) }
