package avro

import (
	"regexp"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	languageName = "avro"
	LibraryKind  = "avro_library"
)

var SupportedExts = []string{".avsc", ".avdl"}

var include = regexp.MustCompile(common.QuotedString + `|\bimport\s+(?:idl|schema)\s*"([^"\n]+)"\s*;`)

func ParseImports(content []byte) []string {
	if types, err := parseSchema(content); err == nil {
		return types.imported()
	}
	return common.ParseIDLStatements(content, include, false)
}

func generated(source common.IDLSource) common.GeneratedNames {
	return common.GeneratedNames{Headers: []string{source.Library + ".hh"}, Java: definedTypes(source.Content)}
}

func NewLanguage() language.Language {
	return common.NewIDLLanguage(common.IDLSpec{
		Name:        languageName,
		NameSuffix:  "_avro",
		Kind:        LibraryKind,
		Defs:        "avro:defs.bzl",
		Exts:        SupportedExts,
		StdPrefix:   "",
		Bindings:    common.IDLBindings("avro", false),
		AbsoluteDep: false,
		Generated:   generated,
		TypeNames:   typeNames,
	}, ParseImports, "add an avro_library that owns that file or type, or an exact # gazelle:resolve avro mapping")
}

func init() { common.RegisterLanguage(NewLanguage) }
