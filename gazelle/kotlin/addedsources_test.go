package kotlin

import (
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestFoldersAGradleScriptAddsToJVMTestsJoinThem(t *testing.T) {
	for _, tc := range []struct{ name, sets, joined string }{
		{"a set by name", `jvmTest { kotlin.srcDir("src/hashing/kotlin") }`, "hashing"},
		{"a named set", `named("jvmTest") { dependencies {}; kotlin.srcDirs("src/hashing/kotlin") }`, "hashing"},
		{"a delegated set", `val commonTest by getting { kotlin.srcDir("src/hashing/kotlin") }`, "hashing"},
		{"a main set", `named("hashingMain") { kotlin.srcDir("src/hashing/kotlin") }`, ""},
		{"a set for another platform", `jsTest { kotlin.srcDir("src/hashing/kotlin") }`, ""},
		{"resources", `jvmTest { resources.srcDir("src/hashing/kotlin") }`, ""},
		{"a folder outside src", `jvmTest { kotlin.srcDir("build/generated/kotlin") }`, ""},
		{"a comment", `jvmTest { } // kotlin.srcDir("src/hashing/kotlin")`, ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "lib/build.gradle.kts", "kotlin {\n  sourceSets {\n    "+tc.sets+"\n  }\n}\n")
			for _, set := range []string{"commonTest", "jvmTest", "hashing"} {
				fixture.Write(t, root, "lib/src/"+set+"/kotlin/A.kt", "class A\n")
			}
			c := config.New()
			c.RepoRoot = root
			added := testProject(c, "lib/src/hashing/kotlin")
			if want := map[bool]string{true: "lib/src"}[tc.joined != ""]; added != want {
				t.Errorf("testProject = %q, want %q", added, want)
			}
			if got := slices.Contains(testRoots(c, "lib/src"), "hashing/kotlin"); got != (tc.joined != "") {
				t.Errorf("testRoots holds hashing = %t, want %t", got, tc.joined != "")
			}
		})
	}
}
