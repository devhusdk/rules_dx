package scala

import (
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
)

const (
	sharedSources = "shared"
	jvmSources    = "jvm"
)

var sourceSetDirs = []string{sharedSources, jvmSources, "js", "native"}

func crossProject(pkg string) (project, sources string, ok bool) {
	dirs := strings.Split(pkg, "/")
	for i, dir := range dirs[:len(dirs)-1] {
		if slices.Contains(sourceSetDirs, dir) && dirs[i+1] == "src" {
			return strings.Join(dirs[:i], "/"), dir, true
		}
	}
	return "", "", false
}

func platformsOf(deps []label.Label) []string {
	var platforms []string
	for _, dep := range deps {
		if _, sources, ok := crossProject(dep.Pkg); ok && sources != sharedSources && !slices.Contains(platforms, sources) {
			platforms = append(platforms, sources)
		}
	}
	return platforms
}

func sourceSets(from label.Label, providers, imported, depended []label.Label) []label.Label {
	_, compiled, _ := crossProject(from.Pkg)
	if compiled == sharedSources && slices.Contains(providers, from) {
		return []label.Label{from}
	}
	platform := compiled
	if platform == "" || platform == sharedSources {
		platform = jvmSources
		platforms := platformsOf(imported)
		if len(platforms) == 0 {
			platforms = platformsOf(depended)
		}
		if len(platforms) > 1 {
			return nil
		}
		if len(platforms) == 1 {
			platform = platforms[0]
		}
	}
	var project string
	chosen := make(map[string]label.Label)
	for i, provider := range providers {
		in, sources, ok := crossProject(provider.Pkg)
		if !ok || i > 0 && in != project {
			return nil
		}
		project = in
		if sources != sharedSources && sources != platform {
			continue
		}
		if _, twice := chosen[sources]; twice {
			return nil
		}
		chosen[sources] = provider
	}
	var out []label.Label
	for _, sources := range []string{sharedSources, platform} {
		if provider, ok := chosen[sources]; ok {
			out = append(out, provider)
		}
	}
	return out
}
