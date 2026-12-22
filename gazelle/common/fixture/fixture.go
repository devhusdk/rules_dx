package fixture

import (
	"context"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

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

func WriteAll(t testing.TB, root string, files map[string]string) {
	t.Helper()
	for name, content := range files {
		Write(t, root, name, content)
	}
}

func Args(t testing.TB, rel string, files map[string]string, regular []string) language.GenerateArgs {
	t.Helper()
	root := t.TempDir()
	WriteAll(t, root, files)
	return language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames},
		Dir:          filepath.Join(root, filepath.FromSlash(rel)),
		Rel:          rel,
		RegularFiles: regular,
	}
}

func GenerateAt(t testing.TB, lang language.Language, rel string, files map[string]string, regular []string) language.GenerateResult {
	t.Helper()
	return lang.GenerateRules(Args(t, rel, files, regular))
}

func Generate(t testing.TB, lang language.Language, files map[string]string, regular []string) language.GenerateResult {
	t.Helper()
	return GenerateAt(t, lang, "pkg/demo", files, regular)
}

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

func Refuse(t testing.TB, lang language.Language, files map[string]string, regular []string) string {
	t.Helper()
	result := Generate(t, lang, files, regular)
	if len(result.Gen) != 0 {
		t.Fatalf("generated %d rules, want 0 with a recorded failure", len(result.Gen))
	}
	return Refusal(t, lang)
}

func ParsedPackage(parsed common.ParsedSource) (string, error) {
	return parsed.Package, parsed.PackageErr
}

type failReadDirFS struct {
	fs.FS
	dir string
}

func FailReadDir(fsys fs.FS, dir string) fs.FS { return failReadDirFS{FS: fsys, dir: dir} }

func (f failReadDirFS) ReadDir(name string) ([]fs.DirEntry, error) {
	if name == f.dir {
		return nil, &fs.PathError{Op: "readdir", Path: name, Err: fs.ErrPermission}
	}
	return fs.ReadDir(f.FS, name)
}

func (f failReadDirFS) Stat(name string) (fs.FileInfo, error) { return fs.Stat(f.FS, name) }
