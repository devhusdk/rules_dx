package common

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"

	"github.com/devhusdk/rules_dx/gazelle/common/linktest"
)

func TestBuildCode(t *testing.T) {
	const sbtProperties = "sbt.version=1.10.7\n"
	for _, tc := range []struct {
		name, rel string
		files     map[string]string
		want      bool
	}{
		{"buildSrc", "buildSrc/src/main/kotlin/a", nil, true},
		{"nested buildSrc", "tools/buildSrc/src/main/java", nil, true},
		{"kotlin accessor", "plugin/src/main/kotlin", map[string]string{"plugin/build.gradle.kts": "plugins {\n  `kotlin-dsl`\n}\n"}, true},
		{"kotlin id", "plugin/src/main/kotlin", map[string]string{"plugin/build.gradle.kts": `plugins { id("java-gradle-plugin") }`}, true},
		{"kotlin DSL id", "plugin/src/main/kotlin", map[string]string{"plugin/build.gradle.kts": `plugins { id("org.gradle.kotlin.kotlin-dsl") version "5.1.2" }`}, true},
		{"groovy id", "plugin/src/test/java/a", map[string]string{"plugin/build.gradle": "plugins { id 'groovy-gradle-plugin' }"}, true},
		{"apply plugin", "src/main/java", map[string]string{"build.gradle": "apply plugin: 'java-gradle-plugin'"}, true},
		{"declared for others", "src/main/java", map[string]string{"build.gradle.kts": `plugins { id("java-gradle-plugin") apply false }`}, false},
		{"declared for others by call", "src/main/java", map[string]string{"build.gradle.kts": "plugins { `kotlin-dsl`.apply(false) }"}, false},
		{"commented out", "src/main/java", map[string]string{"build.gradle": "// id 'java-gradle-plugin'\n/* id 'kotlin-dsl' */"}, false},
		{"library", "lib/src/main/java", map[string]string{"lib/build.gradle": "plugins { id 'java-library' }"}, false},
		{"library in a plugin project", "lib/src/main/java", map[string]string{"build.gradle": "plugins { id 'java-gradle-plugin' }", "lib/build.gradle": "plugins { id 'java-library' }"}, false},
		{"folder beside src", "tools", map[string]string{"build.gradle": "plugins { id 'java-gradle-plugin' }"}, false},
		{"sbt build", "project", map[string]string{"project/build.properties": sbtProperties, "build.sbt": ""}, true},
		{"sbt build of a subfolder", "app/project/src/main/scala", map[string]string{"app/project/build.properties": sbtProperties, "app/project/plugins.sbt": ""}, true},
		{"project folder without sbt", "project/src/main/scala", map[string]string{"project/build.properties": "name=app\n"}, false},
		{"Gradle output", "app/build/generated/sources/a", map[string]string{"app/build.gradle": ""}, true},
		{"Gradle output at the root", "build/generated", map[string]string{"build.gradle.kts": ""}, true},
		{"package named build", "src/main/java/com/acme/build", map[string]string{"build.gradle": ""}, false},
		{"Maven output", "app/target/generated-sources/annotations", map[string]string{"app/pom.xml": ""}, true},
		{"folder named target", "tools/target", map[string]string{"pom.xml": ""}, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			c := buildCodeRepo(t, tc.files)
			if got := buildCode(c, tc.rel); got.err != nil || got.found != tc.want {
				t.Errorf("buildCode(%s) = %+v, want %t", tc.rel, got, tc.want)
			}
		})
	}
}

func TestBuildCodeUnreadable(t *testing.T) {
	c := buildCodeRepo(t, nil)
	linktest.Link(t, "build.gradle", filepath.Join(c.RepoRoot, "build.gradle"))
	if buildCode(c, "src/main/java").err == nil {
		t.Error("buildCode() hides a build file that it cannot read")
	}
}

func buildCodeRepo(t *testing.T, files map[string]string) *config.Config {
	t.Helper()
	c := config.New()
	c.RepoRoot = t.TempDir()
	for name, content := range files {
		file := filepath.Join(c.RepoRoot, name)
		if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(file, []byte(content), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	return c
}
