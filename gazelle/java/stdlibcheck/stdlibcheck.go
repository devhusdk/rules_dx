package stdlibcheck

import (
	"archive/zip"
	"errors"
	"io"
	"maps"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"
	"unicode"
	"unicode/utf8"

	"github.com/bazelbuild/rules_go/go/runfiles"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var packageClause = regexp.MustCompile(`(?m)^package\s+([\w.]+)`)

func openJar(t *testing.T, envVar string) *zip.ReadCloser {
	t.Helper()
	rloc := os.Getenv(envVar)
	if rloc == "" {
		t.Fatalf("env %s is not set", envVar)
	}
	path, err := runfiles.Rlocation(rloc)
	if err != nil {
		t.Fatalf("locate %s: %v", rloc, err)
	}
	jar, err := zip.OpenReader(path)
	if err != nil {
		t.Fatalf("open %s: %v", path, err)
	}
	t.Cleanup(func() {
		if closeErr := jar.Close(); closeErr != nil {
			t.Error(closeErr)
		}
	})
	return jar
}

func ClassPackages(t *testing.T, envVar string, into map[string]bool) {
	t.Helper()
	for _, f := range openJar(t, envVar).File {
		name, ok := strings.CutSuffix(f.Name, ".class")
		if !ok || strings.HasPrefix(name, "META-INF/") {
			continue
		}
		dir, class, ok := strings.CutLast(name, "/")
		if !ok {
			continue
		}
		pkg := strings.ReplaceAll(dir, "/", ".")
		into[pkg] = true
		modules, _ := modulePackages(pkg, class)
		for _, module := range modules {
			into[module] = true
		}
	}
}

func modulePackages(pkg, class string) (packages []string, whole bool) {
	module, ok := strings.CutSuffix(class, "$")
	if !ok {
		return nil, false
	}
	for segment := range strings.SplitSeq(module, "$") {
		if segment == "package" {
			continue
		}
		if r, _ := utf8.DecodeRuneInString(segment); !unicode.IsLower(r) {
			return packages, false
		}
		pkg += "." + segment
		packages = append(packages, pkg)
	}
	return packages, true
}

func ScalaMembers(t *testing.T, envVar string, into map[string]bool) {
	t.Helper()
	for _, f := range openJar(t, envVar).File {
		name, ok := strings.CutSuffix(f.Name, ".class")
		if !ok || strings.HasPrefix(name, "META-INF/") {
			continue
		}
		dir, class, ok := strings.CutLast(name, "/")
		if !ok {
			continue
		}
		pkg := strings.ReplaceAll(dir, "/", ".")
		if !strings.Contains(class, "$") && class != "package" {
			into[pkg+"."+class] = true
			continue
		}
		modules, whole := modulePackages(pkg, class)
		predef := pkg == "scala" && class == "Predef$"
		if !whole && !predef {
			continue
		}
		if len(modules) > 0 {
			pkg = modules[len(modules)-1]
		}
		for _, method := range publicMethods(t, f) {
			first, _ := utf8.DecodeRuneInString(method)
			if !strings.ContainsAny(method, "$<") && (!predef || unicode.IsUpper(first)) {
				into[pkg+"."+method] = true
			}
		}
	}
}

func publicMethods(t *testing.T, f *zip.File) []string {
	t.Helper()
	r, err := f.Open()
	if err != nil {
		t.Fatalf("open %s: %v", f.Name, err)
	}
	class, err := io.ReadAll(r)
	if err = errors.Join(err, r.Close()); err != nil {
		t.Fatalf("read %s: %v", f.Name, err)
	}
	methods, err := methodNames(class)
	if err != nil {
		t.Fatalf("parse %s: %v", f.Name, err)
	}
	return methods
}

func SourcePackages(t *testing.T, envVar, ext string, into map[string]bool) {
	t.Helper()
	for _, f := range openJar(t, envVar).File {
		if !strings.HasSuffix(f.Name, ext) {
			continue
		}
		r, err := f.Open()
		if err != nil {
			t.Fatalf("open %s: %v", f.Name, err)
		}
		src, err := io.ReadAll(r)
		if err = errors.Join(err, r.Close()); err != nil {
			t.Fatalf("read %s: %v", f.Name, err)
		}
		if m := packageClause.FindSubmatch(src); m != nil {
			into[string(m[1])] = true
		}
	}
}

func Check(t *testing.T, file, listed string, want map[string]bool, external []string) {
	t.Helper()
	for _, pkg := range slices.Sorted(maps.Keys(want)) {
		if common.InPackages(pkg, external) {
			t.Errorf("%s ships in the pinned standard library but the external package list excludes it", pkg)
		}
	}
	have := make(map[string]bool)
	for pkg := range strings.FieldsSeq(listed) {
		have[pkg] = true
	}
	var missing, extra []string
	for pkg := range want {
		if !have[pkg] {
			missing = append(missing, pkg)
		}
	}
	for pkg := range have {
		if !want[pkg] {
			extra = append(extra, pkg)
		}
	}
	if len(missing) == 0 && len(extra) == 0 {
		return
	}
	slices.Sort(missing)
	slices.Sort(extra)
	fresh := strings.Join(slices.Sorted(maps.Keys(want)), "\n") + "\n"
	if dir := os.Getenv("TEST_UNDECLARED_OUTPUTS_DIR"); dir != "" {
		if err := os.WriteFile(filepath.Join(dir, filepath.Base(file)), []byte(fresh), 0o644); err != nil {
			t.Errorf("write the fresh %s: %v", file, err)
		}
	}
	t.Errorf("%s drifted from the pinned standard library jars; replace it with the %s this test wrote to its undeclared outputs\nmissing: %s\nextra: %s",
		file, filepath.Base(file), strings.Join(missing, " "), strings.Join(extra, " "))
}
