package common

import (
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
)

type SourceSetPicker func(from label.Label, providers, imported, depended []label.Label) []label.Label

const mainSourceSet = "main"

func mavenSourceSet(pkg string) (module, set string) {
	dirs := strings.Split(pkg, "/")
	for i, dir := range dirs {
		if dir == "src" && i+2 < len(dirs) {
			return strings.Join(dirs[:i], "/"), dirs[i+1]
		}
	}
	return "", mainSourceSet
}

func MavenSourceSets(pick SourceSetPicker) SourceSetPicker {
	return func(from label.Label, providers, imported, depended []label.Label) []label.Label {
		module, set := mavenSourceSet(from.Pkg)
		var main, own []label.Label
		for _, provider := range providers {
			switch in, compiled := mavenSourceSet(provider.Pkg); {
			case compiled == mainSourceSet:
				main = append(main, provider)
			case in == module && compiled == set:
				own = append(own, provider)
			}
		}
		var out []label.Label
		for _, visible := range [][]label.Label{main, own} {
			if len(visible) > 1 {
				if pick == nil {
					return nil
				}
				if visible = pick(from, visible, imported, depended); len(visible) == 0 {
					return nil
				}
			}
			out = append(out, visible...)
		}
		return out
	}
}
