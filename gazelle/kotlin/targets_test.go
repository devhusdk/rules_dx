package kotlin

import (
	"slices"
	"testing"
)

func TestNonJVMOnly(t *testing.T) {
	for name, tc := range map[string]struct {
		script string
		want   []string
	}{
		"js with its settings": {"kotlin {\n  js {\n    nodejs()\n  }\n  sourceSets {\n    commonMain { }\n  }\n}\n", []string{"js"}},
		"native and wasm":      {"kotlin {\n  // targets\n  explicitApi()\n  linuxX64()\n  iosArm64 { }\n  @OptIn(X::class)\n  applyHierarchyTemplate { }\n  wasmJs()\n}\n", []string{"linuxX64", "iosArm64", "wasmJs"}},
		"jvm beside js":        {"kotlin {\n  jvm()\n  js()\n}\n", nil},
		"android beside ios":   {"kotlin {\n  androidTarget()\n  iosArm64()\n}\n", nil},
		"a call that may add":  {"kotlin {\n  configurePlatforms()\n  js()\n}\n", nil},
		"a conditional target": {"kotlin {\n  js()\n  if (full) { jvm() }\n}\n", nil},
		"no target":            {"kotlin {\n  sourceSets { }\n}\n", nil},
		"no kotlin block":      {"plugins {\n  kotlin(\"jvm\")\n}\n", nil},
	} {
		t.Run(name, func(t *testing.T) {
			if got := nonJVMOnly([]byte(tc.script)); !slices.Equal(got, tc.want) {
				t.Errorf("nonJVMOnly(%q) = %q, want %q", tc.script, got, tc.want)
			}
		})
	}
}
