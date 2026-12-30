package kotlin

import (
	"slices"
	"testing"
)

func TestDeclaredOptIns(t *testing.T) {
	cases := []struct {
		name, script string
		main, test   []string
	}{
		{name: "no script body"},
		{
			name:   "a marker only Kotlin/Native has",
			script: `kotlin { compilerOptions { optIn.addAll("kotlinx.cinterop.ExperimentalForeignApi", "a.Kept") } }`,
			main:   []string{"a.Kept"},
			test:   []string{"a.Kept"},
		},
		{
			name:   "all source sets",
			script: `kotlin { sourceSets { all { languageSettings.apply { optIn("a.A") } } } }`,
			main:   []string{"a.A"},
			test:   []string{"a.A"},
		},
		{
			name: "test source sets",
			script: `kotlin { sourceSets { matching { it.name.endsWith("Test") }.all { languageSettings { optIn("t.Matched") } }
				commonTest { languageSettings.optIn("t.Common") }
				val jvmTest by getting { languageSettings.optIn("t.Delegated") } } }`,
			test: []string{"t.Common", "t.Delegated", "t.Matched"},
		},
		{
			name: "source sets of other platforms",
			script: `kotlin { sourceSets { named("linuxMain") { languageSettings.optIn("n.Linux") }
				val jsTest by getting { languageSettings.optIn("n.Js") } } }`,
		},
		{
			name: "compiler options",
			script: `kotlin { compilerOptions { optIn.add("c.Add"); optIn.addAll("c.First", "c.Second")
				freeCompilerArgs.add("-opt-in=c.Flag") } }`,
			main: []string{"c.Add", "c.First", "c.Flag", "c.Second"},
			test: []string{"c.Add", "c.First", "c.Flag", "c.Second"},
		},
		{
			name: "comments and other calls",
			script: `// optIn("x.Comment")
			dependencies { implementation("x.group:artifact:1.0") }`,
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			got := declaredOptIns([]byte(c.script))
			if !slices.Equal(got.main, c.main) || !slices.Equal(got.test, c.test) {
				t.Errorf("got main %v test %v, want main %v test %v", got.main, got.test, c.main, c.test)
			}
		})
	}
}
