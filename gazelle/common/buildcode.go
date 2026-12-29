package common

import (
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var gradleBuildFiles = []string{"build.gradle.kts", "build.gradle"}

var gradlePluginProject = regexp.MustCompile("[\"'`](?:org\\.gradle\\.(?:kotlin\\.)?)?(?:kotlin-dsl|java-gradle-plugin|groovy-gradle-plugin)[\"'`]\\s*\\)?\\s*(\\.?\\s*apply\\s*\\(?\\s*false)?")

func appliesGradlePluginProject(content []byte) bool {
	return slices.ContainsFunc(gradlePluginProject.FindAllSubmatch(StripIDLComments(content, false), -1), func(m [][]byte) bool {
		return len(m[1]) == 0
	})
}

func isSbtBuild(c *config.Config, dir string) bool {
	parent, name := path.Split(dir)
	return name == "project" && IsFile(c, path.Join(dir, "build.properties")) &&
		(HasFileWithExt(c, dir, ".sbt") || HasFileWithExt(c, strings.TrimSuffix(parent, "/"), ".sbt"))
}

func isBuildOutput(c *config.Config, dir string) bool {
	parent, name := path.Split(dir)
	at := func(file string) bool { return IsFile(c, path.Join(parent, file)) }
	switch name {
	case "build":
		return slices.ContainsFunc(gradleBuildFiles, at)
	case "target":
		return at("pom.xml")
	}
	return false
}

type buildToolCode struct {
	found bool
	file  string
	err   error
}

func gradleProjectAt(c *config.Config, dir string) (buildToolCode, bool) {
	for _, name := range gradleBuildFiles {
		file := path.Join(dir, name)
		exists, folder, err := pathKind(c, file)
		if err != nil {
			return buildToolCode{file: file, err: err}, true
		}
		if !exists || folder {
			continue
		}
		return Cached(c, "gradleproject", file, func() buildToolCode {
			content, readErr := ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(file)))
			return buildToolCode{found: readErr == nil && appliesGradlePluginProject(content), file: file, err: readErr}
		}), true
	}
	return buildToolCode{}, false
}

func buildCode(c *config.Config, rel string) buildToolCode {
	var project buildToolCode
	inSrc, decided := false, false
	for dir := range Ancestors(rel) {
		if path.Base(dir) == "buildSrc" || isSbtBuild(c, dir) || isBuildOutput(c, dir) {
			return buildToolCode{found: true}
		}
		if inSrc && !decided {
			project, decided = gradleProjectAt(c, dir)
		}
		inSrc = inSrc || path.Base(dir) == "src"
	}
	return project
}
