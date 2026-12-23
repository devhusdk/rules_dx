package cc

import (
	"os"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"testing"

	bzl "github.com/bazelbuild/buildtools/build"
)

func bzlValue(t *testing.T, envVar, name string) bzl.Expr {
	t.Helper()
	rel := os.Getenv(envVar)
	if rel == "" {
		t.Fatalf("env %s is not set", envVar)
	}
	root := os.Getenv("TEST_SRCDIR")
	if root == "" {
		root = os.Getenv("RUNFILES_DIR")
	}
	if root == "" {
		t.Fatalf("neither TEST_SRCDIR nor RUNFILES_DIR is set")
	}
	data, err := os.ReadFile(filepath.Join(root, rel))
	if err != nil {
		t.Fatalf("read %s: %v", rel, err)
	}
	file, err := bzl.ParseBzl(rel, data)
	if err != nil {
		t.Fatalf("parse %s: %v", rel, err)
	}
	for _, stmt := range file.Stmt {
		assign, ok := stmt.(*bzl.AssignExpr)
		if !ok {
			continue
		}
		if ident, identOK := assign.LHS.(*bzl.Ident); identOK && ident.Name == name {
			return assign.RHS
		}
	}
	t.Fatalf("%s assigns no %s", rel, name)
	return nil
}

func dictValue(t *testing.T, expr bzl.Expr, key string) bzl.Expr {
	t.Helper()
	dict, ok := expr.(*bzl.DictExpr)
	if !ok {
		t.Fatalf("%s is not a dict literal", bzl.FormatString(expr))
	}
	for _, entry := range dict.List {
		if name, nameOK := entry.Key.(*bzl.StringExpr); nameOK && name.Value == key {
			return entry.Value
		}
	}
	t.Fatalf("%s has no key %q", bzl.FormatString(expr), key)
	return nil
}

func stringList(t *testing.T, expr bzl.Expr) []string {
	t.Helper()
	list, ok := expr.(*bzl.ListExpr)
	if !ok {
		t.Fatalf("%s is not a list literal", bzl.FormatString(expr))
	}
	out := make([]string, 0, len(list.List))
	for _, item := range list.List {
		value, valueOK := item.(*bzl.StringExpr)
		if !valueOK {
			t.Fatalf("%s is not a string literal", bzl.FormatString(item))
		}
		out = append(out, value.Value)
	}
	return out
}

func sorted(in []string) []string {
	out := append([]string(nil), in...)
	sort.Strings(out)
	return out
}

func sameSet(a, b []string) bool {
	a, b = sorted(a), sorted(b)
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}
	return true
}

func TestWrapperExtsMatchGazelle(t *testing.T) {
	classes := bzlValue(t, "QUALITY_SOURCES_BZL", "UPSTREAM_CC_CLASS_EXTENSIONS")
	linted := append(stringList(t, dictValue(t, classes, "c")), stringList(t, dictValue(t, classes, "cpp"))...)
	for _, list := range [][]string{SupportedSrcExts, SupportedHdrExts} {
		for _, ext := range list {
			if !slices.Contains(linted, strings.TrimPrefix(ext, ".")) {
				t.Errorf("Gazelle cc extension %q has no c or cpp class in UPSTREAM_CC_CLASS_EXTENSIONS %v", ext, linted)
			}
		}
	}

	cudaSrcs := stringList(t, bzlValue(t, "CUDA_DEFS_BZL", "_CUDA_SRCS"))
	cudaHdrs := stringList(t, bzlValue(t, "CUDA_DEFS_BZL", "_CUDA_HDRS"))
	if !sameSet(cudaSrcs, SupportedCudaSrcExts) {
		t.Errorf("_CUDA_SRCS %v differs from SupportedCudaSrcExts %v", cudaSrcs, SupportedCudaSrcExts)
	}
	for _, ext := range SupportedCudaHdrExts {
		if !slices.Contains(cudaHdrs, ext) {
			t.Errorf("SupportedCudaHdrExts %q is not in _CUDA_HDRS %v", ext, cudaHdrs)
		}
	}
	for _, ext := range cudaSrcs {
		for _, list := range [][]string{SupportedSrcExts, SupportedHdrExts} {
			for _, g := range list {
				if ext == g {
					t.Errorf("CUDA extension %q overlaps Gazelle cc list %v", ext, list)
				}
			}
		}
	}
}
