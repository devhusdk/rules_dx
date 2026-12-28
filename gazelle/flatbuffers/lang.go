package flatbuffers

import (
	"regexp"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	languageName = "flatbuffers"
	LibraryKind  = "flatbuffers_library"
)

var SupportedExts = []string{".fbs"}

var include = regexp.MustCompile(common.QuotedString + `|\binclude\s*"([^"\n]+)"\s*;`)

func ParseImports(content []byte) []string {
	return common.ParseIDLStatements(content, include, false)
}

var definition = regexp.MustCompile(common.QuotedString + `|\bnamespace\s+([\w.]+)\s*;|\b(?:table|struct|enum|union)\s+(\w+)`)

func generated(source common.IDLSource) common.GeneratedNames {
	names := common.GeneratedNames{Headers: []string{source.Stem() + "_generated.h"}}
	pkg := ""
	for _, m := range definition.FindAllSubmatch(common.StripIDLComments(source.Content, false), -1) {
		if len(m[1]) > 0 {
			pkg = string(m[1])
			names.Java = append(names.Java, pkg)
		}
		if len(m[2]) > 0 && pkg != "" {
			names.Java = append(names.Java, pkg+"."+string(m[2]))
		}
	}
	return names
}

func NewLanguage() language.Language {
	return common.NewIDLLanguage(common.IDLSpec{
		Name:        languageName,
		NameSuffix:  "_fbs",
		Kind:        LibraryKind,
		Defs:        "flatbuffers:defs.bzl",
		Exts:        SupportedExts,
		StdPrefix:   "",
		Bindings:    common.IDLBindings("flatbuffers", true),
		AbsoluteDep: false,
		Generated:   generated,
		RustRuntime: "flatbuffers",
		RustModule:  func(stem string) string { return stem + "_generated" },
	}, ParseImports, "add a flatbuffers_library that owns that file or an exact # gazelle:resolve flatbuffers mapping")
}

func init() { common.RegisterLanguage(NewLanguage) }
