package ownership

import (
	"cmp"
	"encoding/json"
	"os"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func TestDeclaredSchemasMatchTheCheck(t *testing.T) {
	data, err := os.ReadFile("schema_testdata/cases.json")
	if err != nil {
		t.Fatal(err)
	}
	var cases []struct {
		Name    string   `json:"name"`
		File    string   `json:"file"`
		Text    string   `json:"text"`
		Schemas []string `json:"schemas"`
	}
	if err = json.Unmarshal(data, &cases); err != nil {
		t.Fatal(err)
	}
	for _, tc := range cases {
		var got []string
		for _, ref := range declaredSchemas(tc.File, []byte(tc.Text)) {
			if schema, inside := schemaPath(tc.File, ref); inside {
				got = append(got, schema)
			}
		}
		if !slices.Equal(got, tc.Schemas) {
			t.Errorf("%s: got %v, want %v", tc.Name, got, tc.Schemas)
		}
	}
}

func TestSchemasOfAGeneratedTarget(t *testing.T) {
	const (
		named = `{"$schema": "../../schemas/s.json"}`
		group = "//schemas:schema_linked_files"
	)
	written := `filegroup(name = "schema_linked_files", srcs = ["s.json"])`
	for _, tc := range []struct {
		name, build   string
		files         map[string]string
		srcs, schemas []string
		schemaBuild   string
		outside       bool
		foreign       bool
		target        string
		refusals      []string
	}{
		{
			name:  "installed package ignored by git",
			files: map[string]string{"a.json": `{"$schema": "../../vendor/acme/s.json"}`, "b.json": `{"$schema": "own.json"}`, "own.json": `{"$ref": "../../vendor/acme/s.json"}`},
			srcs:  []string{"a.json", "b.json", "own.json"}, schemas: []string{"own.json"},
		},
		{name: "none", files: map[string]string{"a.json": "{}"}, srcs: []string{"a.json"}},
		{
			name:    "followed references",
			files:   map[string]string{"a.json": `{"$schema": "s.json"}`, "s.json": `{"$ref": "with%20id.json#/x"}`, "with id.json": `{"$ref": "s.json"}`},
			srcs:    []string{"a.json", "s.json", "with id.json"},
			schemas: []string{"s.json", "with id.json"},
		},
		{name: "remote", files: map[string]string{"a.json": `{"$schema": "https://e.test/s.json"}`}, srcs: []string{"a.json"}},
		{
			name: "missing", files: map[string]string{"a.json": `{"$schema": "gone.json"}`}, srcs: []string{"a.json"},
			refusals: []string{"ownership: pkg/demo/a.json names the schema pkg/demo/gone.json, which does not exist"},
		},
		{
			name: "missing TOML", files: map[string]string{"a.toml": "#:schema gone.json\n"}, srcs: []string{"a.toml"}, target: "toml_files",
			refusals: []string{"ownership: pkg/demo/a.toml names the schema pkg/demo/gone.json, which does not exist"},
		},
		{
			name: "missing YAML", files: map[string]string{"a.yaml": "# yaml-language-server: $schema=gone.json\nk: 1\n"}, srcs: []string{"a.yaml"}, target: "yaml_files",
			refusals: []string{"ownership: pkg/demo/a.yaml names the schema pkg/demo/gone.json, which does not exist"},
		},
		{
			name: "missing reference", files: map[string]string{"a.json": `{"$schema": "s.json"}`, "s.json": `{"$ref": "gone.json"}`},
			srcs: []string{"a.json", "s.json"}, schemas: []string{"s.json"},
			refusals: []string{"ownership: pkg/demo/s.json names the schema pkg/demo/gone.json, which does not exist"},
		},
		{
			name: "reference resolved against a remote id", files: map[string]string{"a.json": `{"$schema": "s.json"}`, "s.json": `{"$id": "https://e.test/s.json", "$ref": "gone.json"}`},
			srcs: []string{"a.json", "s.json"}, schemas: []string{"s.json"},
		},
		{
			name: "missing and ignored by git", files: map[string]string{"a.json": `{"$schema": "../../vendor/acme/gone.json"}`}, srcs: []string{"a.json"},
		},
		{
			name:        "other package",
			files:       map[string]string{"a.json": named, "b.json": "{}"},
			srcs:        []string{"a.json", "b.json"},
			schemas:     []string{group},
			schemaBuild: written,
		},
		{
			name:        "reference into another package",
			files:       map[string]string{"a.json": `{"$schema": "own.json"}`, "own.json": `{"$ref": "../../schemas/s.json"}`},
			srcs:        []string{"a.json", "own.json"},
			schemas:     []string{group, "own.json"},
			schemaBuild: written,
		},
		{
			name:        "other package with the name of the group taken",
			files:       map[string]string{"a.json": named, "b.json": "{}"},
			srcs:        []string{"b.json"},
			schemaBuild: `genrule(name = "schema_linked_files", outs = ["x"], cmd = "")`,
			foreign:     true,
		},
		{
			name:    "other package outside the run",
			files:   map[string]string{"a.json": named, "b.json": "{}"},
			srcs:    []string{"b.json"},
			outside: true,
			foreign: true,
		},
		{
			name:        "other package with an ignore line",
			files:       map[string]string{"a.json": named, "b.json": "{}"},
			srcs:        []string{"b.json"},
			schemaBuild: "# gazelle:ignore",
			foreign:     true,
		},
		{
			name:        "other package with an ignore line and a group",
			files:       map[string]string{"a.json": named},
			srcs:        []string{"a.json"},
			schemas:     []string{group},
			schemaBuild: "# gazelle:ignore\n\n" + written,
		},
		{
			name:        "other package with a language list without ownership",
			files:       map[string]string{"a.json": named, "b.json": "{}"},
			srcs:        []string{"b.json"},
			schemaBuild: "# gazelle:lang dispatch,go",
			foreign:     true,
		},
		{
			name:        "other package outside the run with a group",
			files:       map[string]string{"a.json": named},
			srcs:        []string{"a.json"},
			schemas:     []string{group},
			schemaBuild: written,
			outside:     true,
		},
		{
			name:        "other package with a label",
			build:       `json_library(name = "json_files", srcs = ["a.json"], schemas = ["//schemas:s.json"])`,
			files:       map[string]string{"a.json": named},
			srcs:        []string{"a.json"},
			schemas:     []string{group},
			schemaBuild: written,
		},
		{
			name:        "other package with a kept label",
			build:       "json_library(name = \"json_files\", srcs = [\"a.json\"], schemas = [\n\"//schemas:s.json\", # keep\n])",
			files:       map[string]string{"a.json": named},
			srcs:        []string{"a.json"},
			schemas:     []string{"//schemas:s.json"},
			schemaBuild: written,
		},
		{
			name:    "other package outside the run with a label",
			build:   `json_library(name = "json_files", srcs = [], schemas = ["//schemas:s.json"])`,
			files:   map[string]string{"a.json": named},
			srcs:    []string{"a.json"},
			schemas: []string{"//schemas:s.json"},
			outside: true,
		},
		{
			name:        "other package with a group written by hand",
			build:       `json_library(name = "json_files", srcs = [], schemas = ["//schemas:mine"])`,
			files:       map[string]string{"a.json": named},
			srcs:        []string{"a.json"},
			schemas:     []string{"//schemas:mine"},
			schemaBuild: `filegroup(name = "mine", srcs = ["s.json"])`,
		},
		{
			name:        "other package and listed",
			build:       `json_library(name = "json_files", srcs = ["a.json"])`,
			files:       map[string]string{"a.json": named},
			srcs:        []string{"a.json"},
			schemas:     []string{group},
			schemaBuild: written,
		},
		{
			name:    "other package without a group and listed",
			build:   `json_library(name = "json_files", srcs = ["a.json"])`,
			files:   map[string]string{"a.json": named},
			srcs:    []string{"a.json"},
			outside: true,
		},
		{
			name:    "no longer named",
			build:   `json_library(name = "json_files", srcs = ["a.json"], schemas = ["s.json", ":other", "//schemas:schema_linked_files", "//schemas:mine"])`,
			files:   map[string]string{"a.json": "{}", "s.json": "{}"},
			srcs:    []string{"a.json", "s.json"},
			schemas: []string{":other", "//schemas:mine"},
		},
		{
			name:    "TOML",
			files:   map[string]string{"a.toml": "#:schema sub/s.json\nk = 1\n", "sub/s.json": "{}"},
			srcs:    []string{"a.toml"},
			schemas: []string{"sub/s.json"},
			target:  "toml_files",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			common.TakeUncheckedFiles()
			files := map[string]string{".gitignore": "/vendor/", "vendor/acme/s.json": "{}", "schemas/BUILD.bazel": tc.schemaBuild, "schemas/s.json": "{}", "pkg/demo/BUILD.bazel": tc.build}
			regular := []string{"BUILD.bazel"}
			for name, content := range tc.files {
				files["pkg/demo/"+name] = content
				if !strings.Contains(name, "/") {
					regular = append(regular, name)
				}
			}
			slices.Sort(regular)
			args := fixture.Args(t, "pkg/demo", files, regular)
			if tc.outside {
				args.Config.Exts = map[string]any{}
				common.SetRunScope(args.Config, func(rel string) bool { return rel == args.Rel })
			}
			file := resolved(t, args, tc.build, tc.refusals...)
			target := cmp.Or(tc.target, "json_files")
			var got *rule.Rule
			for _, r := range file.Rules {
				if r.Name() == target {
					got = r
				}
			}
			if got == nil {
				t.Fatalf("no %s", target)
			}
			if srcs := got.AttrStrings("srcs"); !slices.Equal(srcs, tc.srcs) {
				t.Errorf("srcs = %v, want %v", srcs, tc.srcs)
			}
			if schemas := got.AttrStrings("schemas"); !slices.Equal(schemas, tc.schemas) {
				t.Errorf("schemas = %v, want %v", schemas, tc.schemas)
			}
			unchecked := common.TakeUncheckedFiles()
			if tc.foreign != (len(unchecked) == 1 && unchecked[0].Rule == "//schemas:s.json") {
				t.Errorf("unchecked = %v", unchecked)
			}
		})
	}
}
