package avro

import (
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

func TestParseImportsFindsTheTypesASchemaDoesNotDefine(t *testing.T) {
	for _, tc := range []struct {
		name, schema string
		want         []string
	}{
		{"full name", `{"type":"record","name":"Line","namespace":"dx.b","fields":[{"name":"start","type":"dx.a.Point"}]}`, []string{"dx.a.Point"}},
		{"own namespace", `{"type":"record","name":"dx.b.Line","namespace":"ignored","fields":[{"name":"start","type":"Point"}]}`, []string{"dx.b.Point"}},
		{"no namespace", `{"type":"record","name":"Line","fields":[{"name":"start","type":"Point"}]}`, []string{"Point"}},
		{"unions, arrays and maps", `[{"type":"array","items":"a.A"},{"type":"map","values":["null","a.B"]},"a.C"]`, []string{"a.A", "a.B", "a.C"}},
		{"nested type object", `{"type":"record","name":"R","fields":[{"name":"x","type":{"type":{"type":"array","items":"a.A"}}}]}`, []string{"a.A"}},
		{"nested namespace", `{"type":"record","name":"a.R","fields":[{"name":"x","type":{"type":"record","name":"b.S","fields":[{"name":"y","type":"T"}]}},{"name":"z","type":"T"}]}`, []string{"a.T", "b.T"}},
		{"itself and primitives", `{"type":"record","name":"a.Node","fields":[{"name":"next","type":["null","Node"]},{"name":"at","type":{"type":"long","logicalType":"timestamp-millis"}}]}`, nil},
		{"defaults and docs", `{"type":"enum","name":"a.E","doc":"b.C","symbols":["X"],"default":"X"}`, nil},
		{"comments", "// b.C\n{\"type\":\"array\",/* */\"items\":\"a.A\"}", []string{"a.A"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := ParseImports([]byte(tc.schema)); !slices.Equal(got, tc.want) {
				t.Errorf("ParseImports = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestIDLTypes(t *testing.T) {
	for _, tc := range []struct {
		name, idl string
		want      []string
	}{
		{"protocol", "@namespace(\"a.b\")\nprotocol P {\n  record R { string s = \"record Q {\"; }\n  @namespace(\"c\") enum E { X }\n  fixed F(16);\n  error Bad { string why; }\n  // record Skipped {}\n  void send(R r) throws Bad;\n}\n", []string{"a.b.R", "c.E", "a.b.F", "a.b.Bad"}},
		{"schema syntax", "namespace a.b;\nschema R;\nrecord R { int x; }\n", []string{"a.b.R"}},
		{"no namespace", "protocol P { record `R` { int x; } }", []string{"R"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := idlTypes([]byte(tc.idl)); !slices.Equal(got, tc.want) {
				t.Errorf("idlTypes = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestTypeNamesRejectsBrokenSchemas(t *testing.T) {
	cases := map[string]struct {
		file, content, want string
	}{
		"trailing comma": {"user.avsc", "{\n  \"type\": \"record\",\n}\n", "line 3 column 1"},
		"after comment":  {"user.avsc", "/* a\n b */\n{,}\n", "line 3 column 2"},
		"valid schema":   {"user.avsc", `{"type": "enum", "name": "E"}`, ""},
		"idl":            {"user.avdl", "protocol P { record R {} }", ""},
	}
	for name, tc := range cases {
		t.Run(name, func(t *testing.T) {
			path := filepath.Join(t.TempDir(), tc.file)
			if err := os.WriteFile(path, []byte(tc.content), 0o600); err != nil {
				t.Fatal(err)
			}
			_, err := typeNames(path)
			if tc.want == "" && err != nil {
				t.Fatal(err)
			}
			if tc.want != "" && (err == nil || !strings.Contains(err.Error(), tc.want)) {
				t.Fatalf("typeNames error = %v, want %q", err, tc.want)
			}
		})
	}
}
