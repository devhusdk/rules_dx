package common

import (
	"strings"
	"testing"
)

func TestNamedLockResolvesImports(t *testing.T) {
	cases := []struct {
		name, eco, lockText string
		imports             map[string]string
		unknown, manifest   string
	}{
		{
			name: "hex",
			eco:  "hex",
			lockText: `{"ecosystem": "hex", "packages": [
				{"name": "cowlib", "provides": ["app:cowlib", "cow_http", "cow_qs"]},
				{"name": "phoenix", "provides": ["Phoenix", "Phoenix.Channel", "app:phoenix"]},
				{"name": "phoenix_live_view", "provides": ["Phoenix.LiveView", "app:phoenix_live_view"]},
				{"name": "uuid_erl", "provides": ["app:uuid", "uuid"]}
			]}`,
			imports: map[string]string{
				"Phoenix.Channel":        "@hex//phoenix",
				"Phoenix.Endpoint":       "@hex//phoenix",
				"Phoenix.LiveView.Route": "@hex//phoenix_live_view",
				"cow_http":               "@hex//cowlib",
				"uuid":                   "@hex//uuid_erl",
				ErlangAppImport + "uuid": "@hex//uuid_erl",
			},
			unknown:  "cow_unknown",
			manifest: ManifestName("hex"),
		},
		{
			name:     "julia",
			eco:      "julia",
			lockText: `{"Example": {"version": "0.5.5"}, "OrderedCollections": {"version": "1.8.1"}}`,
			imports: map[string]string{
				"Example":            "@julia//:Example",
				"OrderedCollections": "@julia//:OrderedCollections",
			},
			unknown:  "Ordered",
			manifest: ManifestName("julia"),
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			cfg, root := externalConfig(t)
			dotFile(t, root, LockName(tc.eco), tc.lockText)
			if errs := ConfigureExternal(cfg, "", nil); errs != nil {
				t.Fatal(errs)
			}
			for imp, want := range tc.imports {
				got, _ := ExternalLabels(cfg, tc.eco, imp)
				if labelStrings(got) != want {
					t.Errorf("%s = %q, want %q", imp, labelStrings(got), want)
				}
			}
			got, hint := ExternalLabels(cfg, tc.eco, tc.unknown)
			if got != nil || !strings.Contains(hint, tc.manifest) {
				t.Errorf("%s = %v, %q; want a hint naming %s", tc.unknown, got, hint, tc.manifest)
			}
		})
	}
}
