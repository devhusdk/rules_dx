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
			name:     "hex",
			eco:      "hex",
			lockText: `{"ecosystem": "hex", "packages": [{"name": "jason", "provides": ["jason"]}, {"name": "phoenix_live_view", "provides": ["phoenix_live_view"]}], "schema": 1}`,
			imports: map[string]string{
				"Jason":                   "@hex//jason",
				"Jason.Encoder":           "@hex//jason",
				"Phoenix.LiveView.Router": "@hex//phoenix_live_view",
			},
			unknown:  "Local",
			manifest: ManifestName("hex"),
		},
		{
			name:     "hex from rebar",
			eco:      "hex",
			lockText: `{"ecosystem": "hex", "inputs": {"rebar.config": "0", "rebar.lock": "0"}, "packages": [{"name": "cowboy"}, {"name": "cowlib"}]}`,
			imports: map[string]string{
				"cowboy":                   "@hex//cowboy",
				"cowboy_req":               "@hex//cowboy",
				ErlangAppImport + "cowlib": "@hex//cowlib",
			},
			unknown:  "cow_http",
			manifest: RebarConfig,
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
		{
			name:     "nuget",
			eco:      "nuget",
			lockText: `{"ecosystem": "nuget", "groups": {"main": [{"name": "Newtonsoft.Json"}, {"name": "Azure.Core"}], "docs": [{"name": "Newtonsoft.Json"}, {"name": "Docfx.Common"}]}, "schema": 1}`,
			imports: map[string]string{
				"Newtonsoft.Json":      "@nuget//newtonsoft.json",
				"Newtonsoft.Json.Linq": "@nuget//newtonsoft.json",
				"Azure.Core":           "@nuget//azure.core",
				"Docfx.Common":         "@nuget.docs//docfx.common",
			},
			unknown:  "Missing.Namespace",
			manifest: ManifestName("nuget"),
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
