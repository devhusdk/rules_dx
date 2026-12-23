package golang

import (
	"reflect"
	"slices"
	"testing"
)

func parseImports(src string) ([]string, error) {
	file, err := ParseFile([]byte(src))
	return file.Imports, err
}

func TestParseImportsLocalKeptQualified(t *testing.T) {
	got, err := parseImports("package demo\n\nimport (\n\t\"fmt\"\n\t\"rules_dx/go/tests/fixtures/hello\"\n)\n")
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"fmt", "rules_dx/go/tests/fixtures/hello"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("imports = %v, want %v", got, want)
	}
}

func TestParseImportsThirdPartyKeptFull(t *testing.T) {
	got, err := parseImports("package demo\n\nimport _ \"github.com/x/y\"\n")
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"github.com/x/y"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("imports = %v, want %v", got, want)
	}
}

func TestParseImportsCommentsAndStringsInert(t *testing.T) {
	got, err := parseImports("package demo\n\n// import \"rules_dx/fake/comment\"\n/* import \"rules_dx/fake/block\" */\nimport \"fmt\"\n\nvar s = \"import rules_dx/fake/string\"\n")
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"fmt"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("imports = %v, want %v", got, want)
	}
}

func TestParseImportsDedupedSorted(t *testing.T) {
	got, err := parseImports("package demo\n\nimport (\n\t\"rules_dx/zeta\"\n\t\"rules_dx/alpha\"\n\t\"rules_dx/zeta\"\n)\n")
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"rules_dx/alpha", "rules_dx/zeta"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("imports = %v, want %v", got, want)
	}
}

func TestParseImportsEmptyPathInert(t *testing.T) {
	got, err := parseImports("package demo\n\nimport \"\"\n")
	if err != nil {
		t.Fatal(err)
	}
	if len(got) != 0 {
		t.Errorf("imports = %v, want empty", got)
	}
}

func TestParseImportsUnparseableFails(t *testing.T) {
	if _, err := parseImports("package demo\n\nimport (\n"); err == nil {
		t.Fatal("ParseFile succeeded on an unparseable file")
	}
}

func TestParseFilePackage(t *testing.T) {
	got, err := ParseFile([]byte("package demo\n"))
	if err != nil || got.Package != "demo" {
		t.Errorf("ParseFile = %+v, %v; want package demo, nil", got, err)
	}
	if _, parseErr := ParseFile([]byte("package\n")); parseErr == nil {
		t.Fatal("ParseFile succeeded on an unparseable package clause")
	}
}

func TestIsStdLibExact(t *testing.T) {
	for _, name := range []string{"fmt", "net/http", "encoding/json", "encoding/json/v2", "sync/atomic", "syscall/js", "testing"} {
		if !IsStdLib(name) {
			t.Errorf("IsStdLib(%q) = false, want true", name)
		}
	}
	for _, name := range []string{"", "hello", "rules_dx/go/tests/fixtures/hello", "github.com/x/y", "fmtx", "net/httpx"} {
		if IsStdLib(name) {
			t.Errorf("IsStdLib(%q) = true, want false", name)
		}
	}
}

func TestIsCgoImportExact(t *testing.T) {
	if !IsCgoImport("C") {
		t.Error(`IsCgoImport("C") = false, want true`)
	}
	for _, name := range []string{"", "c", "C/", "C/x", "fmt", "runtime/cgo"} {
		if IsCgoImport(name) {
			t.Errorf("IsCgoImport(%q) = true, want false", name)
		}
	}
	if IsStdLib("C") {
		t.Error(`IsStdLib("C") = true, want false (cgo is never stdlib)`)
	}
}

func TestParseImportsCgoSurfaces(t *testing.T) {
	got, err := parseImports("package demo\n\nimport \"C\"\n")
	if err != nil {
		t.Fatal(err)
	}
	if len(got) != 1 || got[0] != "C" {
		t.Fatalf("imports cgo = %v, want [C] for fail-closed detection", got)
	}
}

func TestParseFileExcluded(t *testing.T) {
	cases := []struct {
		name    string
		src     string
		want    bool
		wantErr bool
	}{
		{"no constraint", "package demo\n", false, false},
		{"ignore", "//go:build ignore\n\npackage main\n", true, false},
		{"tools", "//go:build tools\n\npackage tools\n", true, false},
		{"plus build ignore", "// +build ignore\n\npackage main\n", true, false},
		{"go build overrides plus build", "//go:build linux\n// +build ignore\n\npackage demo\n", false, false},
		{"linux", "//go:build linux\n\npackage demo\n", false, false},
		{"not windows and amd64", "//go:build !windows && amd64\n\npackage demo\n", false, false},
		{"linux and tools", "//go:build linux && tools\n\npackage tools\n", true, false},
		{"not tools", "//go:build !tools\n\npackage demo\n", false, false},
		{"linux and windows", "//go:build linux && windows\n\npackage demo\n", true, false},
		{"android and linux", "//go:build android && linux\n\npackage demo\n", false, false},
		{"amd64 and arm64", "//go:build amd64 && arm64\n\npackage demo\n", true, false},
		{"after package clause", "package demo\n\n//go:build ignore\n", false, false},
		{"custom tag", "//go:build integration\n\npackage demo\n", false, false},
		{"custom tag and linux", "//go:build integration && linux\n\npackage demo\n", false, false},
		{"not custom tag", "//go:build !integration\n\npackage demo\n", false, false},
		{"ignore or custom tag", "//go:build ignore || integration\n\npackage demo\n", false, false},
		{"plus build custom tag", "// +build integration\n\npackage demo\n", false, false},
		{"tools and custom tag", "//go:build tools && integration\n\npackage tools\n", true, false},
		{"two oses and custom tag", "//go:build linux && windows && integration\n\npackage demo\n", true, false},
		{"unix and windows", "//go:build unix && windows\n\npackage demo\n", true, false},
		{"unix and js", "//go:build unix && js\n\npackage demo\n", true, false},
		{"unix and wasip1", "//go:build unix && wasip1\n\npackage demo\n", true, false},
		{"unix and linux", "//go:build unix && linux\n\npackage demo\n", false, false},
		{"unix", "//go:build unix\n\npackage demo\n", false, false},
		{"not unix and windows", "//go:build !unix && windows\n\npackage demo\n", false, false},
		{"unix or windows", "//go:build unix || windows\n\npackage demo\n", false, false},
		{"malformed", "//go:build &&\n\npackage demo\n", false, true},
		{"ignore with unparseable imports", "//go:build ignore\n\npackage main\n\nimport (\n", true, false},
		{"unparseable imports", "//go:build linux\n\npackage demo\n\nimport (\n", false, true},
		{"ignore with unparseable package clause", "//go:build ignore\n\npackage\n", false, true},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := ParseFile([]byte(tc.src))
			if (err != nil) != tc.wantErr {
				t.Fatalf("ParseFile error = %v, wantErr %v", err, tc.wantErr)
			}
			if got.Excluded != tc.want {
				t.Errorf("ParseFile excluded = %v, want %v", got.Excluded, tc.want)
			}
		})
	}
}

func TestHasBenchmarks(t *testing.T) {
	cases := []struct {
		src  string
		want bool
	}{
		{"package p\nimport \"testing\"\nfunc BenchmarkA(b *testing.B) {}\n", true},
		{"package p\nimport \"testing\"\nfunc Benchmark(b *testing.B) {}\n", true},
		{"package p\nimport \"testing\"\nfunc BenchmarkA(t *testing.T) {}\n", false},
		{"package p\nimport \"testing\"\nfunc (x X) BenchmarkA(b *testing.B) {}\n", false},
		{"package p\nfunc Other() {}\n", false},
	}
	for _, c := range cases {
		if got, err := HasBenchmarks([]byte(c.src)); got != c.want || err != nil {
			t.Errorf("HasBenchmarks(%q) = %v, %v; want %v", c.src, got, err, c.want)
		}
	}
}

func TestParseFileEmbeds(t *testing.T) {
	const embeds = "package p\n\nimport _ \"embed\"\n\n"
	cases := []struct {
		name    string
		src     string
		want    []string
		wantErr bool
	}{
		{"words", embeds + "//go:embed a.txt all:static\nvar a string\n", []string{"a.txt", "all:static"}, false},
		{"several directives", embeds + "//go:embed a.txt\n//go:embed b.txt\nvar a string\n", []string{"a.txt", "b.txt"}, false},
		{"quoted", embeds + "//go:embed \"a b.txt\" `c d.txt` e.txt\nvar a string\n", []string{"a b.txt", "c d.txt", "e.txt"}, false},
		{"unterminated quote", embeds + "//go:embed \"a b.txt\nvar a string\n", nil, true},
		{"inside a string", embeds + "var a = `\n//go:embed a.txt\n`\n", nil, false},
		{"syntax error elsewhere", embeds + "func broken( {\n\n//go:embed a.txt\nvar a string\n", []string{"a.txt"}, false},
		{"embed not imported", "package p\n\n//go:embed a.txt\nvar a string\n", nil, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := ParseFile([]byte(tc.src))
			if (err != nil) != tc.wantErr {
				t.Fatalf("ParseFile error = %v, wantErr %v", err, tc.wantErr)
			}
			if !slices.Equal(got.Embeds, tc.want) {
				t.Errorf("ParseFile embeds = %q, want %q", got.Embeds, tc.want)
			}
		})
	}
}
