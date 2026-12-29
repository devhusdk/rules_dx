package common

import (
	"fmt"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestLockResolvesEveryRegistryEcosystem(t *testing.T) {
	if len(lockRegistry) == 0 {
		t.Fatal("lock registry is empty")
	}
	for _, e := range lockRegistry {
		t.Run(e.Ecosystem, func(t *testing.T) {
			cfg, root := externalConfig(t)
			dotFile(t, root, e.Lock, fmt.Sprintf(`{"ecosystem": %q, "packages": [
				{"name": "alpha", "provides": ["alpha", "alpha/util"]},
				{"name": "alpha-extra", "provides": ["alpha/util/deep"]}]}`, e.Ecosystem))
			dotFile(t, root, "sub/"+e.Lock, fmt.Sprintf(`{"ecosystem": %q, "packages": [{"name": "beta", "provides": ["beta"]}]}`, e.Ecosystem))
			if errs := ConfigureExternal(cfg, "", nil); errs != nil {
				t.Fatal(errs)
			}
			hub, below := "@"+e.Hub+"//", "@"+e.Hub+"//alpha"
			if e.Ecosystem == "cabal" || e.Ecosystem == "terraform" {
				hub, below = "@"+e.Hub+"//:", ""
			}
			for imp, want := range map[string]string{
				"alpha":           hub + "alpha",
				"alpha/util":      hub + "alpha",
				"alpha/util/deep": hub + "alpha-extra",
				"alpha/util/x":    below,
			} {
				got, _ := ExternalLabels(cfg, e.Ecosystem, imp)
				if labelStrings(got) != want {
					t.Errorf("%s = %q, want %q", imp, labelStrings(got), want)
				}
			}
			edited := e.Manifest
			if e.Ecosystem == "cabal" {
				edited = ".cabal"
			}
			got, hint := ExternalLabels(cfg, e.Ecosystem, "unknown")
			if got != nil || !strings.Contains(hint, edited) || !strings.Contains(hint, e.Lock) {
				t.Errorf("unknown = %v, %q; want a hint naming %s", got, hint, edited)
			}
			if errs := ConfigureExternal(cfg, "sub", nil); errs != nil {
				t.Fatal(errs)
			}
			got, _ = ExternalLabels(cfg, e.Ecosystem, "beta")
			if want := strings.Replace(hub, "//", "_sub//", 1) + "beta"; labelStrings(got) != want {
				t.Errorf("beta = %q, want %q", labelStrings(got), want)
			}
		})
	}
}

func TestIsLockFile(t *testing.T) {
	for name, want := range map[string]bool{
		"pnpm-lock.yaml":    true,
		"package-lock.json": true,
		"go.sum":            true,
		"app.opam.locked":   true,
		"opam.lock.json":    true,
		"package.json":      false,
		"vcpkg.json":        false,
		"app.opam":          false,
	} {
		if got := IsLockFile(name); got != want {
			t.Errorf("IsLockFile(%q) = %v, want %v", name, got, want)
		}
	}
}

func TestLockLookupTrimsNamespaces(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "composer.lock.json", `{"ecosystem": "composer", "packages": [
		{"name": "psr/http-factory", "provides": ["Psr\\Http\\Message\\RequestFactoryInterface", "Tied"]},
		{"name": "psr/http-message", "provides": ["Psr\\Http\\Message\\RequestInterface", "Tied"]},
		{"name": "slim/psr7", "provides": ["Slim\\Psr7"], "extra": {"composer_functions": ["Psr\\Http\\send", "emit"]}}]}`)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	for name, want := range map[string]string{
		`Psr\Http\Message\RequestFactoryInterface`: "@composer//psr/http-factory",
		`Psr\Http\Message\RequestInterface`:        "@composer//psr/http-message",
		`Psr\Http\Message\Missing`:                 "",
		`Slim\Psr7\Factory\UriFactory`:             "@composer//slim/psr7",
		`emit`:                                     "@composer//slim/psr7",
		`emit\Name`:                                "",
		`Psr\Http\send`:                            "@composer//slim/psr7",
		`Tied\Name`:                                "@composer//psr/http-factory,@composer//psr/http-message",
	} {
		if got, _ := ExternalLabels(cfg, "composer", name); labelStrings(got) != want {
			t.Errorf("%s = %q, want %q", name, labelStrings(got), want)
		}
	}
}

func TestLockLookupDubModules(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "dub.lock.json", `{"ecosystem": "dub", "packages": [{"name": "vibe-d", "provides": ["vibe_d.core"]}, {"name": "silly", "provides": ["silly"]}, {"name": "mixed", "provides": ["mixed.sub"]}]}`)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	for module, want := range map[string]string{
		"silly":                "@dub//silly",
		"vibe_d.core.log":      "@dub//vibe-d",
		"mixed.sub.thing":      "@dub//mixed",
		"std.stdio":            "",
		"unknown_package.core": "",
	} {
		got, _ := ExternalLabels(cfg, "dub", module)
		if labelStrings(got) != want {
			t.Errorf("%s = %q, want %q", module, labelStrings(got), want)
		}
	}
	if _, hint := ExternalLabels(cfg, "dub", "other.x"); !strings.Contains(hint, "no package in dub.lock.json provides other.x") {
		t.Errorf("hint = %q", hint)
	}
}

func TestLockLookupNugetNamespaces(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "nuget.lock.json", `{"ecosystem": "nuget", "packages": [
		{"name": "Azure.Core", "provides": ["Azure.Core"]},
		{"name": "FSharp.Core", "provides": ["FSharp.Core"]},
		{"name": "Newtonsoft.Json", "provides": ["Newtonsoft.Json"]},
		{"name": "NUnit", "provides": ["nunit.framework"]},
		{"name": "Polly.v8", "provides": []},
		{"name": "xunit", "provides": []},
		{"name": "xunit.v3", "provides": []},
		{"name": "xunit.runner", "provides": ["Xunit", "Xunit.Sdk", "xunit.runner"]},
		{"name": "Shop", "provides": ["Shop", "Shop.Data"]},
		{"name": "Shop.Extras", "provides": ["Shop.Data", "Shop.Extras", "Shop.Odd"]},
		{"name": "Rpc.Core.Api", "provides": ["Rpc.Core"]},
		{"name": "Tools", "provides": ["Rpc.Core", "Split"]},
		{"name": "Other", "provides": ["Split"]},
		{"name": "Fake.Core.Context", "provides": ["Fake.Core"]},
		{"name": "Fake.Core.Target", "provides": ["Fake.Core"]}]}`)
	dotFile(t, root, "Directory.Packages.props", `<?xml version="1.0" encoding="iso-8859-1"?><Project><ItemGroup><PackageVersion Include="Fake.Core.Target" Version="6.1.4" /></ItemGroup></Project>`)
	dotFile(t, root, "legacy/nuget.lock.json", `{"ecosystem": "nuget", "packages": [{"name": "Newtonsoft.Json", "provides": ["Newtonsoft.Json"]}]}`)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	legacy := cfg.Clone()
	if errs := ConfigureExternal(legacy, "legacy", nil); errs != nil {
		t.Fatal(errs)
	}
	below := legacy.Clone()
	if errs := ConfigureExternal(below, "legacy/app", nil); errs != nil {
		t.Fatal(errs)
	}
	for _, tc := range []struct {
		name, namespace, want string
		cfg                   *config.Config
	}{
		{"exact", "Azure.Core", "@nuget//azure.core", cfg},
		{"namespace below the package", "Newtonsoft.Json.Linq", "@nuget//newtonsoft.json", cfg},
		{"assembly named unlike its package", "NUnit.Framework.Constraints", "@nuget//nunit", cfg},
		{"F# core module", "Microsoft.FSharp.Reflection", "@nuget//fsharp.core", cfg},
		{"F# core without its package", "Microsoft.FSharp.Reflection", "", legacy},
		{"package name before an assembly", "Xunit", "@nuget//xunit", cfg},
		{"package named after its major version", "Polly.Retry", "@nuget//polly.v8", cfg},
		{"namespace of a package that only refers to others", "Xunit.Sdk", "@nuget//xunit", cfg},
		{"namespace a package shares with its extension", "Shop.Data", "@nuget//shop", cfg},
		{"namespace only an extension provides", "Shop.Odd", "@nuget//shop.extras", cfg},
		{"namespace shorter than its package", "Rpc.Core", "@nuget//rpc.core.api", cfg},
		{"namespace of packages of which the project names one", "Fake.Core", "@nuget//fake.core.target", cfg},
		{"namespace of unrelated packages", "Split", "@nuget//tools,@nuget//other", cfg},
		{"namespace above every package", "Azure", "", cfg},
		{"second set", "Newtonsoft.Json", "@nuget_legacy//newtonsoft.json", legacy},
		{"directory below the second set", "Newtonsoft.Json", "@nuget_legacy//newtonsoft.json", below},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got, _ := ExternalLabels(tc.cfg, "nuget", tc.namespace); labelStrings(got) != tc.want {
				t.Errorf("%s = %q, want %q", tc.namespace, labelStrings(got), tc.want)
			}
		})
	}
}

func TestLockLookupSplitsOnColonOnlyForCpan(t *testing.T) {
	for _, e := range lockRegistry {
		t.Run(e.Ecosystem, func(t *testing.T) {
			cfg, root := externalConfig(t)
			dotFile(t, root, e.Lock, fmt.Sprintf(`{"ecosystem": %q, "packages": [{"name": "alpha", "provides": ["alpha"]}]}`, e.Ecosystem))
			if errs := ConfigureExternal(cfg, "", nil); errs != nil {
				t.Fatal(errs)
			}
			want := ""
			if e.Ecosystem == "cpan" {
				want = "@" + e.Hub + "//alpha"
			}
			got, _ := ExternalLabels(cfg, e.Ecosystem, "alpha::beta")
			if labelStrings(got) != want {
				t.Errorf("alpha::beta = %q, want %q", labelStrings(got), want)
			}
		})
	}
}

func TestLockHubNamesNestedDirectoryWithDots(t *testing.T) {
	for eco, tc := range map[string]struct{ lockText, imp, want string }{
		"dub":   {`{"ecosystem": "dub", "packages": [{"name": "silly", "provides": ["silly"]}]}`, "silly", "@dub_tests.fixtures.my-app//silly"},
		"hex":   {`{"ecosystem": "hex", "packages": [{"name": "jason", "provides": ["Jason"]}]}`, "Jason", "@hex_tests.fixtures.my-app//jason"},
		"julia": {`{"Example": {}}`, "Example", "@julia_tests.fixtures.my-app//:Example"},
		"nuget": {`{"ecosystem": "nuget", "packages": [{"name": "Docfx.Common", "provides": ["Docfx.Common"]}]}`, "Docfx.Common", "@nuget_tests.fixtures.my-app//docfx.common"},
	} {
		t.Run(eco, func(t *testing.T) {
			cfg, root := externalConfig(t)
			lock := "tests/fixtures/my-app/" + LockName(eco)
			dotFile(t, root, lock, tc.lockText)
			if errs := ConfigureExternal(cfg, "", nil); errs != nil {
				t.Fatal(errs)
			}
			nested := cfg.Clone()
			if errs := ConfigureExternal(nested, "tests/fixtures/my-app", nil); errs != nil {
				t.Fatal(errs)
			}
			got, _ := ExternalLabels(nested, eco, tc.imp)
			if labelStrings(got) != tc.want {
				t.Errorf("%s = %q, want %q", tc.imp, labelStrings(got), tc.want)
			}
			directive := "dx_external " + eco + " " + lock + " " + HubName(eco) + "_tests.fixtures.my-app\""
			if hint := ExternalElsewhere(cfg, eco, tc.imp); !strings.Contains(hint, directive) {
				t.Errorf("hint outside the set = %q, want it to contain %q", hint, directive)
			}
		})
	}
}

func TestLockedTypeScript5FollowsTheNearestImporter(t *testing.T) {
	lock := func(importers string) map[string]string {
		return map[string]string{"pnpm-lock.yaml": "lockfileVersion: '9.0'\nimporters:\n" + importers}
	}
	at := func(importer, version string) string {
		return "  " + importer + ":\n    devDependencies:\n      typescript:\n        specifier: x\n        version: " + version + "\n"
	}
	for name, tc := range map[string]struct {
		files map[string]string
		rel   string
		want  bool
	}{
		"no lock":                {map[string]string{}, "", false},
		"no typescript":          {lock("  .: {}\n"), "", false},
		"root 5":                 {lock(at(".", "5.9.3")), "web/src", true},
		"root 6":                 {lock(at(".", "6.0.3")), "", false},
		"own 6 under root 5":     {lock(at(".", "5.9.3") + at("web", "6.0.3")), "web/src", false},
		"own 5 under root 6":     {lock(at(".", "6.0.3") + at("web", "5.4.5(x@1)")), "web", true},
		"root without, all 5":    {lock(at("a", "5.9.3") + at("b", "5.0.4")), "", true},
		"root without, one is 6": {lock(at("a", "5.9.3") + at("b", "6.0.3")), "", false},
		"alias of another name":  {lock(at(".", "'@x/native@7.0.0'")), "", false},
		"second document":        {lock("  .: {}\n---\nimporters:\n" + at(".", "5.9.3")), "", true},
	} {
		t.Run(name, func(t *testing.T) {
			_, got, err := LockedTypeScript5(buildCodeRepo(t, tc.files), tc.rel)
			if err != nil {
				t.Fatal(err)
			}
			if got != tc.want {
				t.Errorf("LockedTypeScript5 = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestNugetMetaPackagesProvideWhatTheyDependOn(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "nuget.lock.json", `{"ecosystem": "nuget", "packages": [
		{"name": "Web.Bundle", "provides": [], "deps": ["Web.Server", "Web.Tools"]},
		{"name": "Web.Server", "provides": ["Web.Hosting"], "deps": ["web.model"]},
		{"name": "Web.Model", "provides": ["Web.Model"], "deps": ["Web.Server"]},
		{"name": "Web.Tools", "provides": []},
		{"name": "Web.Client", "provides": ["Web.Client"], "deps": ["Web.Model"]}]}`)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	for _, tc := range []struct{ name, namespace, want string }{
		{"direct dependency", "Web.Hosting", "@nuget//web.server,@nuget//web.bundle"},
		{"transitive dependency", "Web.Model", "@nuget//web.model,@nuget//web.bundle"},
		{"package with its own namespace carries nothing", "Web.Client", "@nuget//web.client"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := labelStrings(externalProviders(cfg, "nuget", tc.namespace)); got != tc.want {
				t.Errorf("%s = %q, want %q", tc.namespace, got, tc.want)
			}
		})
	}
}
