package golang

import (
	"path"
	"regexp"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedExts = []string{".go"}

func nativeSources(files []string) []string {
	var out, headers []string
	assembles := false
	for _, name := range files {
		if ignoredByGo(name) {
			continue
		}
		switch path.Ext(name) {
		case ".s":
			assembles = true
			out = append(out, name)
		case ".syso":
			out = append(out, name)
		case ".h":
			headers = append(headers, name)
		}
	}
	if assembles {
		out = append(out, headers...)
	}
	return out
}

const LibraryKind = "go_library"

const BinaryKind = "go_binary"

const TestKind = "go_test"

const BenchmarkKind = "go_bench"

func IsTestSource(name string) bool {
	return strings.HasSuffix(path.Base(name), "_test.go")
}

var majorVersion = regexp.MustCompile(`^v[0-9]+$`)

func goRootHint(args language.GenerateArgs, rep common.Reporter) string {
	if args.Rel != "" || args.Config == nil {
		return ""
	}
	module, ok := goImportPath(args.Config, args.Rel, rep)
	if !ok {
		return ""
	}
	parts := strings.Split(module, "/")
	last := parts[len(parts)-1]
	if majorVersion.MatchString(last) && len(parts) > 1 {
		last = parts[len(parts)-2]
	}
	return last
}

type Claimant = common.Claimant
