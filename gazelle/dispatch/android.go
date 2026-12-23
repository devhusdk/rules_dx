package dispatch

import (
	"path"
	"strconv"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"
	bzl "github.com/bazelbuild/buildtools/build"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const androidApkKind = "android_apk"

func checkAndroid(args language.GenerateArgs, fail common.FailFunc) {
	if args.File == nil {
		return
	}
	names := make(map[string]bool, len(args.File.Rules))
	for _, r := range args.File.Rules {
		names[r.Name()] = true
	}
	for _, r := range args.File.Rules {
		if r.Kind() != androidApkKind {
			continue
		}
		rel, ok := localManifest(r, names)
		if !ok {
			continue
		}
		content, ok := common.ReadReported(fail, "android", args.Dir, args.Rel, rel)
		if !ok {
			continue
		}
		report := func(problem string) {
			fail(common.InPackage(args.Rel), "android: //%s:%s: manifest %s%s", args.Rel, r.Name(), rel, problem)
		}
		m, err := common.ParseAndroidManifest(content)
		if err != nil {
			report(": " + err.Error())
			continue
		}
		if pkg, pkgOK := effectivePackage(r); pkgOK && m.Package != "" && m.Package != pkg {
			report(" declares package " + strconv.Quote(m.Package) + ", want " + strconv.Quote(pkg) + "; set custom_package or fix the manifest")
		}
		if api, apiOK := minOSLevel(r.Attr("min_os")); apiOK && m.MinSDK != 0 && api != m.MinSDK {
			report(" declares minSdkVersion " + strconv.Itoa(m.MinSDK) + ", but min_os is " + strconv.Itoa(api))
		}
	}
}

func localManifest(r *rule.Rule, names map[string]bool) (string, bool) {
	s, ok := r.Attr("manifest").(*bzl.StringExpr)
	if !ok {
		return "", false
	}
	v := s.Value
	if strings.HasPrefix(v, "//") || strings.HasPrefix(v, "@") || v == "" {
		return "", false
	}
	v = strings.TrimPrefix(v, ":")
	if strings.Contains(v, ":") || path.IsAbs(v) || names[v] {
		return "", false
	}
	return v, true
}

func effectivePackage(r *rule.Rule) (string, bool) {
	if e := r.Attr("custom_package"); e != nil {
		s, ok := e.(*bzl.StringExpr)
		if !ok {
			return "", false
		}
		if s.Value != "" {
			return s.Value, true
		}
	}
	s, ok := r.Attr("app_id").(*bzl.StringExpr)
	if !ok || s.Value == "" {
		return "", false
	}
	return s.Value, true
}

func minOSLevel(e bzl.Expr) (int, bool) {
	dict, ok := e.(*bzl.DictExpr)
	if !ok {
		return 0, false
	}
	for _, entry := range dict.List {
		key, keyOK := entry.Key.(*bzl.StringExpr)
		value, valueOK := entry.Value.(*bzl.StringExpr)
		if !keyOK || !valueOK || key.Value != "android" {
			continue
		}
		n, err := strconv.Atoi(value.Value)
		return n, err == nil
	}
	return 0, false
}
