package protobuf

import (
	"path"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

var SupportedExts = []string{".proto"}

const (
	LibraryKind  = "protobuf_library"
	upstreamKind = "proto_library"
	suffix       = "_proto"
	wellKnown    = "google/protobuf/"
)

func isLibrary(r *rule.Rule) bool { return r.Kind() == LibraryKind || r.Kind() == upstreamKind }

func DirTargetName(dir string) (string, error) {
	name, err := common.DirTargetName(dir)
	if err != nil {
		return "", err
	}
	return name + suffix, nil
}

func WellKnownLabel(imp string) (string, bool) {
	rest, ok := strings.CutPrefix(imp, wellKnown)
	if !ok || path.Dir(rest) != "." {
		return "", false
	}
	stem, ok := strings.CutSuffix(rest, ".proto")
	if !ok || stem == "" {
		return "", false
	}
	return "@protobuf//:" + stem + suffix, true
}
