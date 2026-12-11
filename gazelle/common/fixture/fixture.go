// Package fixture builds throwaway source trees and runs a gazelle language over them.
package fixture

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

// Write creates the slash-separated file name under root with content, making parent directories.
func Write(t testing.TB, root, name, content string) {
	t.Helper()
	file := filepath.Join(root, filepath.FromSlash(name))
	if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(file, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

// WriteAll calls Write for every name and content in files.
func WriteAll(t testing.TB, root string, files map[string]string) {
	t.Helper()
	for name, content := range files {
		Write(t, root, name, content)
	}
}

// Args writes files into a temporary repo and returns the GenerateArgs for package rel with regular as its files.
func Args(t testing.TB, rel string, files map[string]string, regular []string) language.GenerateArgs {
	t.Helper()
	root := t.TempDir()
	WriteAll(t, root, files)
	return language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, filepath.FromSlash(rel)),
		Rel:          rel,
		RegularFiles: regular,
	}
}

// GenerateAt runs lang.GenerateRules on package rel of a temporary repo holding files.
func GenerateAt(t testing.TB, lang language.Language, rel string, files map[string]string, regular []string) language.GenerateResult {
	t.Helper()
	return lang.GenerateRules(Args(t, rel, files, regular))
}

// Generate runs lang.GenerateRules on pkg/demo of a temporary repo holding files, with regular as its files.
func Generate(t testing.TB, lang language.Language, files map[string]string, regular []string) language.GenerateResult {
	t.Helper()
	return GenerateAt(t, lang, "pkg/demo", files, regular)
}

// GenerateRoot runs lang.GenerateRules on the root package of a temporary repo named repoName holding files.
func GenerateRoot(t testing.TB, lang language.Language, repoName string, files map[string]string) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	var regular []string
	for name, content := range files {
		if err := os.WriteFile(filepath.Join(root, name), []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
		regular = append(regular, name)
	}
	return lang.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root, RepoName: repoName},
		Dir:          root,
		Rel:          "",
		RegularFiles: regular,
	})
}

// CheckRootLibrary checks that lang turns files into one library of kind named after the repo, or lib, with srcs.
func CheckRootLibrary(t *testing.T, lang language.Language, kind string, files map[string]string, srcs string) {
	t.Helper()
	for _, tc := range []struct{ repoName, want string }{{"demo-repo", "demo_repo"}, {"", "lib"}} {
		result := GenerateRoot(t, lang, tc.repoName, files)
		if len(result.Gen) != 1 || result.Gen[0].Kind() != kind || result.Gen[0].Name() != tc.want {
			t.Fatalf("repo %q: generated %+v, want one %s(%s)", tc.repoName, result.Gen, kind, tc.want)
		}
		if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != srcs {
			t.Errorf("repo %q: srcs = %q, want %s", tc.repoName, got, srcs)
		}
	}
}

// Refusal returns the one failure message lang recorded in common.Errors.
func Refusal(t testing.TB, lang language.Language) string {
	t.Helper()
	lm, ok := lang.(language.LifecycleManager)
	if !ok {
		t.Fatalf("%T does not implement language.LifecycleManager", lang)
	}
	lm.AfterResolvingDeps(context.Background())
	got := common.Errors.Take()
	if len(got) != 1 {
		t.Fatalf("refusals = %#v, want exactly one", got)
	}
	return got[0].Message
}

// Refuse generates pkg/demo from files with lang, requires that no rule came out, and returns its Refusal.
func Refuse(t testing.TB, lang language.Language, files map[string]string, regular []string) string {
	t.Helper()
	result := Generate(t, lang, files, regular)
	if len(result.Gen) != 0 {
		t.Fatalf("generated %d rules, want 0 with a recorded failure", len(result.Gen))
	}
	return Refusal(t, lang)
}
