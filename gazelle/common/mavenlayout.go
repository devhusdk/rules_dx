package common

import (
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
)

type SourceSetPicker func(from label.Label, providers, imported, depended []label.Label) []label.Label

const (
	mainSourceSet   = "main"
	commonPlatform  = "common"
	jvmPlatform     = "jvm"
	androidPlatform = "android"
)

func mavenSourceSet(pkg string) (module, set string) {
	module, set, ok := mavenModule(pkg)
	if !ok {
		return "", mainSourceSet
	}
	return module, set
}

func mavenModule(pkg string) (module, set string, ok bool) {
	dirs := strings.Split(pkg, "/")
	found := -1
	for i, dir := range dirs {
		if dir != "src" || i+2 >= len(dirs) {
			continue
		}
		if isLanguageFolder(dirs[i+2]) {
			found = i
			break
		}
		if found < 0 {
			found = i
		}
	}
	if found < 0 {
		return "", "", false
	}
	return strings.Join(dirs[:found], "/"), dirs[found+1], true
}

func isLanguageFolder(dir string) bool {
	return slices.Contains([]string{"java", "kotlin", "scala", "proto", "protobuf"}, dir) || strings.HasPrefix(dir, "scala-")
}

func ofModule(from label.Label, providers []label.Label) []label.Label {
	module, _, ok := mavenModule(from.Pkg)
	if !ok {
		return providers
	}
	own := slices.DeleteFunc(slices.Clone(providers), func(provider label.Label) bool {
		in, _, inModule := mavenModule(provider.Pkg)
		return !inModule || in != module
	})
	if len(own) == 0 {
		return providers
	}
	return own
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
		main = ofModule(from, main)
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

func KotlinSourceSets() SourceSetPicker {
	maven := MavenSourceSets(nil)
	return func(from label.Label, providers, imported, depended []label.Label) []label.Label {
		module, sets := multiplatformSets(providers)
		if sets == nil {
			return maven(from, providers, imported, depended)
		}
		in, set := mavenSourceSet(from.Pkg)
		platform, isMain := strings.CutSuffix(set, "Main")
		if isMain && in == module {
			return visibleSets(sets, platform)
		}
		if !isMain {
			platform = strings.TrimSuffix(set, "Test")
		}
		if platform == set || platform == commonPlatform {
			var ok bool
			if platform, ok = consumedPlatform(sets, depended); !ok {
				return nil
			}
		}
		if _, ok := sets[platform]; ok {
			return visibleSets(sets, platform)
		}
		if platform == jvmPlatform || platform == androidPlatform {
			return nil
		}
		var others []string
		for other := range sets {
			if other != commonPlatform && other != jvmPlatform && other != androidPlatform {
				others = append(others, other)
			}
		}
		if len(others) > 1 {
			return nil
		}
		return visibleSets(sets, others...)
	}
}

func multiplatformSets(providers []label.Label) (module string, sets map[string]label.Label) {
	sets = make(map[string]label.Label)
	for i, provider := range providers {
		in, set := mavenSourceSet(provider.Pkg)
		platform, ok := strings.CutSuffix(set, "Main")
		if _, twice := sets[platform]; !ok || twice || i > 0 && in != module {
			return "", nil
		}
		module = in
		sets[platform] = provider
	}
	return module, sets
}

func visibleSets(sets map[string]label.Label, platforms ...string) []label.Label {
	var out []label.Label
	for _, platform := range append([]string{commonPlatform}, platforms...) {
		if provider, ok := sets[platform]; ok && !slices.Contains(out, provider) {
			out = append(out, provider)
		}
	}
	return out
}

func consumedPlatform(sets map[string]label.Label, depended []label.Label) (string, bool) {
	var chosen []string
	for platform, provider := range sets {
		if platform != commonPlatform && slices.Contains(depended, provider) {
			chosen = append(chosen, platform)
		}
	}
	if len(chosen) > 0 {
		return chosen[0], len(chosen) == 1
	}
	for _, platform := range []string{jvmPlatform, androidPlatform} {
		if _, ok := sets[platform]; ok {
			return platform, true
		}
	}
	return "", false
}
