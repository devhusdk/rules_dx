package protobuf

import (
	"path"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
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

func WellKnownLabel(c *config.Config, imp string) (label.Label, bool) {
	rest, ok := strings.CutPrefix(imp, wellKnown)
	if !ok || path.Dir(rest) != "." {
		return label.NoLabel, false
	}
	stem, ok := strings.CutSuffix(rest, ".proto")
	if !ok || stem == "" {
		return label.NoLabel, false
	}
	return common.ModuleLabel(c, "protobuf", "", stem+suffix), true
}
