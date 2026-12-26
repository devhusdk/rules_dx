package ownership

import (
	"encoding/json"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/merger"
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
	const named = `{"$schema": "../../schemas/s.json"}`
	for _, tc := range []struct {
		name, build   string
		files         map[string]string
		srcs, schemas []string
		foreign       bool
		target        string
	}{
		{"none", "", map[string]string{"a.json": "{}"}, []string{"a.json"}, nil, false, "json_files"},
		{
			"followed references", "",
			map[string]string{"a.json": `{"$schema": "s.json"}`, "s.json": `{"$ref": "with%20id.json#/x"}`, "with id.json": `{"$ref": "s.json"}`},
			[]string{"a.json", "s.json", "with id.json"},
			[]string{"s.json", "with id.json"},
			false,
			"json_files",
		},
		{"remote", "", map[string]string{"a.json": `{"$schema": "https://e.test/s.json"}`}, []string{"a.json"}, nil, false, "json_files"},
		{"missing", "", map[string]string{"a.json": `{"$schema": "gone.json"}`}, []string{"a.json"}, nil, false, "json_files"},
		{"other package", "", map[string]string{"a.json": named, "b.json": "{}"}, []string{"b.json"}, nil, true, "json_files"},
		{
			"other package with a label", `json_library(name = "json_files", srcs = [], schemas = ["//schemas:s.json"])`,
			map[string]string{"a.json": named},
			[]string{"a.json"},
			[]string{"//schemas:s.json"},
			false,
			"json_files",
		},
		{
			"other package and listed", `json_library(name = "json_files", srcs = ["a.json"])`,
			map[string]string{"a.json": named},
			[]string{"a.json"},
			nil,
			false,
			"json_files",
		},
		{
			"no longer named", `json_library(name = "json_files", srcs = ["a.json"], schemas = ["s.json", ":other"])`,
			map[string]string{"a.json": "{}", "s.json": "{}"},
			[]string{"a.json", "s.json"},
			[]string{":other"},
			false,
			"json_files",
		},
		{
			"TOML", "",
			map[string]string{"a.toml": "#:schema sub/s.json\nk = 1\n", "sub/s.json": "{}"},
			[]string{"a.toml"},
			[]string{"sub/s.json"},
			false,
			"toml_files",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			common.TakeUncheckedFiles()
			files := map[string]string{"schemas/BUILD.bazel": "", "schemas/s.json": "{}", "pkg/demo/BUILD.bazel": tc.build}
			regular := []string{"BUILD.bazel"}
			for name, content := range tc.files {
				files["pkg/demo/"+name] = content
				if !strings.Contains(name, "/") {
					regular = append(regular, name)
				}
			}
			slices.Sort(regular)
			args := fixture.Args(t, "pkg/demo", files, regular)
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			lang := NewLanguage()
			result := fixture.GenerateAndFinish(lang, args)
			fixture.WantRefusals(t, lang, nil)
			merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, lang.Kinds(), nil)
			var got *rule.Rule
			for _, r := range file.Rules {
				if r.Name() == tc.target {
					got = r
				}
			}
			if got == nil {
				t.Fatalf("no %s", tc.target)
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
