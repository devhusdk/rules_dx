package common

import (
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
)

type SourceSetPicker func(from label.Label, providers, imported, depended []label.Label) []label.Label

const (
	mainSourceSet   = "main"
	testSourceSet   = "test"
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
		below := dirs[i+1:]
		if dir != "src" || len(below) == 0 || len(below) == 1 && !isSourceSet(below[0]) {
			continue
		}
		if len(below) == 1 || isLanguageFolder(below[1]) {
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

func isSourceSet(dir string) bool {
	return dir == mainSourceSet || dir == testSourceSet || strings.HasSuffix(dir, "Main") || strings.HasSuffix(dir, "Test")
}

func isLanguageFolder(dir string) bool {
	return slices.Contains([]string{"java", JavaTemplates, "kotlin", "scala", "proto", "protobuf"}, dir) || strings.HasPrefix(dir, "scala-")
}

func inTestSourceSet(pkg string) bool {
	_, set, ok := mavenModule(pkg)
	return ok && (set == testSourceSet || strings.HasSuffix(set, "Test"))
}

func testsOwnModule(from, dep label.Label) bool {
	joined := path.Base(from.Pkg) == "src" && strings.HasSuffix(from.Name, joinedTestSuffix)
	if dep.Repo != "" || !joined && !inTestSourceSet(from.Pkg) {
		return false
	}
	module, _, _ := mavenModule(from.Pkg)
	if joined {
		module = strings.TrimPrefix(path.Dir(from.Pkg), ".")
	}
	in, _, ok := mavenModule(dep.Pkg)
	if path.Base(dep.Pkg) == "src" {
		in, ok = strings.TrimPrefix(path.Dir(dep.Pkg), "."), true
	}
	return ok && in == module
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
	pickVisible := func(from label.Label, providers, imported, depended []label.Label) []label.Label {
		if pick != nil {
			if picked := pick(from, providers, imported, depended); len(picked) > 0 {
				return picked
			}
		}
		if own := ofModule(from, providers); len(own) == 1 {
			return own
		}
		return nil
	}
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
				if visible = pickVisible(from, visible, imported, depended); len(visible) == 0 {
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
		if _, ok := sets[platform]; !ok || platform == commonPlatform {
			if platform, ok = consumedPlatform(sets, depended); !ok {
				return nil
			}
		}
		return visibleSets(sets, platform)
	}
}

func multiplatformSets(providers []label.Label) (module string, sets map[string]label.Label) {
	sets = make(map[string]label.Label)
	for i, provider := range providers {
		in, set := mavenSourceSet(provider.Pkg)
		platform, ok := strings.CutSuffix(set, "Main")
		platforms := []string{platform}
		if path.Base(provider.Pkg) == "src" {
			in, ok = strings.TrimPrefix(path.Dir(provider.Pkg), "."), true
			platforms = []string{commonPlatform, jvmPlatform}
		}
		if !ok || i > 0 && in != module {
			return "", nil
		}
		module = in
		for _, platform := range platforms {
			if _, twice := sets[platform]; twice {
				return "", nil
			}
			sets[platform] = provider
		}
	}
	return module, sets
}

func visibleSets(sets map[string]label.Label, chosen string) []label.Label {
	var out []label.Label
	for _, platform := range []string{commonPlatform, chosen} {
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

func inMavenTestFolder(file string) bool {
	dirs := strings.Split(path.Dir(file), "/")
	for i := 0; i+2 < len(dirs); i++ {
		set := dirs[i+1]
		if dirs[i] == "src" && isLanguageFolder(dirs[i+2]) && (set != mainSourceSet && isSourceSet(set) || androidInstrumented("src/"+set)) {
			return true
		}
	}
	return false
}

func mavenTestMove(file, rel, pkg, language string) string {
	module, _, ok := mavenModule(path.Dir(file))
	if !ok {
		module = rel
	}
	target := path.Join(module, "src", testSourceSet, language, strings.ReplaceAll(pkg, ".", "/"), path.Base(file))
	return "mkdir -p " + path.Dir(target) + " && git mv " + file + " " + target
}
