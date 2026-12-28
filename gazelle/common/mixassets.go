package common

import (
	"cmp"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var mixAssetPackages = map[string]string{
	"phoenix-colocated": "phoenix_live_view",
	"tailwindcss":       "tailwind",
}

func MixGivesAsset(c *config.Config, rel, spec string) bool {
	if _, mix := NearestDir(c, rel, ManifestName("hex")); !mix {
		return false
	}
	name := NpmPackageName(spec)
	labels, _ := ExternalLabels(c, "hex", ErlangAppImport+cmp.Or(mixAssetPackages[name], name))
	return len(labels) > 0
}
