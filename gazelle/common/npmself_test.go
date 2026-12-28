package common

import (
	"os"
	"path/filepath"
	"slices"
	"testing"
)

func TestSelfImport(t *testing.T) {
	for _, tc := range []struct {
		name, manifest, rel, imp string
		want                     []string
	}{
		{"one file", `{"name": "own", "exports": "./index.js"}`, "", "own", []string{"index.js"}},
		{"one file has no subpath", `{"name": "own", "exports": "./index.js"}`, "", "own/index.js", nil},
		{"scoped name from a subfolder", `{"name": "@a/own", "exports": {"./x": "./src/x.js"}}`, "examples", "@a/own/x", []string{"src/x.js"}},
		{"conditions keep their order", `{"name": "own", "exports": {".": {"browser": "./b.js", "types": "./i.d.ts", "default": {"require": "./i.cjs", "default": "./i.js"}}}}`, "", "own", []string{"i.js", "i.cjs"}},
		{"conditions without subpaths", `{"name": "own", "exports": {"require": "./i.cjs", "import": "./i.js"}}`, "", "own", []string{"i.js", "i.cjs"}},
		{"longest pattern", `{"name": "own", "exports": {"./*": "./any/*.js", "./lib/*": "./lib/*", "./lib/a*.js": "./a/*.js"}}`, "", "own/lib/abc.js", []string{"a/bc.js"}},
		{"closed subpath", `{"name": "own", "exports": {"./*": "./*.js", "./private/*": null}}`, "", "own/private/x", nil},
		{"list", `{"name": "own", "exports": {".": [{"deno": "./d.js"}, "./i.js"]}}`, "", "own", []string{"i.js"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			c, root := externalConfig(t)
			dotFile(t, root, "package.json", tc.manifest)
			if err := ConfigureTSPaths(c, tc.rel); err != nil {
				t.Fatal(err)
			}
			got, ok := selfImportOf(c, tc.imp)
			if !ok || !slices.Equal(got.files, tc.want) || got.manifest.String() != RootPackageJSON {
				t.Errorf("files = %q, manifest = %s, found = %v, want %q", got.files, got.manifest, ok, tc.want)
			}
		})
	}
}

func TestNoSelfImport(t *testing.T) {
	c, root := externalConfig(t)
	dotFile(t, root, "package.json", `{"name": "own", "exports": "./index.js"}`)
	dotFile(t, root, "closed/package.json", `{"name": "closed", "main": "./index.js"}`)
	for _, tc := range []struct{ rel, imp string }{
		{"", "other"},
		{"", "own-more"},
		{"closed", "own"},
		{"closed", "closed"},
	} {
		if err := ConfigureTSPaths(c, tc.rel); err != nil {
			t.Fatal(err)
		}
		if got, ok := selfImportOf(c, tc.imp); ok {
			t.Errorf("%s in %q = %v, want none", tc.imp, tc.rel, got.files)
		}
	}
}

func TestOwnNameHint(t *testing.T) {
	c, root := externalConfig(t)
	dotFile(t, root, "package.json", `{"name": "own", "exports": "./dist/index.js"}`)
	for name, want := range map[string]string{
		"own/x": `package.json has this name, but no "exports" entry that leads to a source file for this import`,
		"other": `add "other" to package.json dependencies`,
		"#lib":  `add an "imports" entry for "#lib" to package.json`,
	} {
		if got := NpmMissingHint(c, "", name); got != want {
			t.Errorf("hint of %s = %q, want %q", name, got, want)
		}
	}
}

func TestResolvesThroughManifest(t *testing.T) {
	c, root := externalConfig(t)
	for dir, tc := range map[string]struct {
		manifest string
		want     bool
	}{
		"exports":    {`{"name": "own", "exports": "./index.js"}`, true},
		"nameless":   {`{"exports": "./index.js"}`, false},
		"closed":     {`{"name": "own", "exports": null}`, false},
		"imports":    {`{"imports": {"#lib": "./lib.js"}}`, true},
		"broken":     {`{"name": "own", "exports":`, false},
		"wrong_type": {`{"name": 5, "exports": "./index.js"}`, false},
	} {
		dotFile(t, root, dir+"/package.json", tc.manifest)
		if got, err := ResolvesThroughManifest(c, dir); got != tc.want || err != nil {
			t.Errorf("%s = %v, %v, want %v", dir, got, err, tc.want)
		}
	}
	if err := os.MkdirAll(filepath.Join(root, "folder", "package.json"), 0o755); err != nil {
		t.Fatal(err)
	}
	if _, err := ResolvesThroughManifest(c, "folder"); err == nil {
		t.Error("a package.json that cannot be read gives no error")
	}
}

func TestSubpathImportHint(t *testing.T) {
	c, root := externalConfig(t)
	dotFile(t, root, "package.json", `{"imports": {"#lib/*": "./src/*"}}`)
	want := `package.json has an "imports" entry for this import, but it leads to no source file`
	if got := NpmMissingHint(c, "", "#lib/gone"); got != want {
		t.Errorf("hint = %q, want %q", got, want)
	}
}
