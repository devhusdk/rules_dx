package capnproto

import (
	"regexp"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	languageName = "capnproto"
	LibraryKind  = "capnproto_library"
)

var SupportedExts = []string{".capnp"}

var include = regexp.MustCompile(common.QuotedString + `|\bimport\s*"([^"\n]+)"`)

func ParseImports(content []byte) []string {
	return common.ParseIDLStatements(content, include, true)
}

var javaAnnotation = regexp.MustCompile(`\$(?:[\w.]+\.)?(package|outerClassname)\s*\(\s*"([^"\n]*)"\s*\)|` + common.QuotedString)

func generated(source common.IDLSource) common.GeneratedNames {
	names := common.GeneratedNames{Headers: []string{source.Path + ".h"}}
	var pkg, class string
	for _, m := range javaAnnotation.FindAllSubmatch(common.StripIDLComments(source.Content, true), -1) {
		switch string(m[1]) {
		case "package":
			pkg = string(m[2])
		case "outerClassname":
			class = string(m[2])
		}
	}
	if pkg == "" {
		return names
	}
	names.Java = append(names.Java, pkg)
	if class != "" {
		names.Java = append(names.Java, pkg+"."+class)
	}
	return names
}

func NewLanguage() language.Language {
	return common.NewIDLLanguage(common.IDLSpec{
		Name:        languageName,
		NameSuffix:  "_capnp",
		Kind:        LibraryKind,
		Defs:        "capnproto:defs.bzl",
		Exts:        SupportedExts,
		StdPrefix:   "/capnp/",
		Bindings:    common.IDLBindings("capnproto", true),
		AbsoluteDep: true,
		Generated:   generated,
		RustRuntime: "capnp",
		RustModule:  func(stem string) string { return strings.ReplaceAll(stem, "-", "_") + "_capnp" },
	}, ParseImports, "add a capnproto_library that owns that file or an exact # gazelle:resolve capnproto mapping")
}

func init() { common.RegisterLanguage(NewLanguage) }
