//go:build !windows

package ownership

import (
	"os"
	"path/filepath"
	"slices"
	"strings"
	"syscall"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func captureStderr(t *testing.T, run func()) []string {
	t.Helper()
	file, err := os.Create(filepath.Join(t.TempDir(), "stderr"))
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		if closeErr := file.Close(); closeErr != nil {
			t.Error(closeErr)
		}
	}()
	original := os.Stderr
	os.Stderr = file
	defer func() { os.Stderr = original }()
	run()
	content, err := os.ReadFile(file.Name())
	if err != nil {
		t.Fatal(err)
	}
	return slices.Collect(strings.Lines(string(content)))
}

func link(target string) func(string) error {
	return func(file string) error { return os.Symlink(target, file) }
}

func intoLocked(file string) error {
	dir := filepath.Join(filepath.Dir(file), "shut")
	if err := os.Mkdir(dir, 0); err != nil {
		return err
	}
	return os.Symlink(filepath.Join(dir, "conf.yaml"), file)
}

func pipe(file string) error { return syscall.Mkfifo(file, 0o600) }

func locked(file string) error { return os.WriteFile(file, []byte("kind: Config\n"), 0) }

func TestGenerateReadsOnlyTheSniffedFilesItNeeds(t *testing.T) {
	skipped := []string{"ownership: pkg/demo: skipped conf.yaml: "}
	unlessRoot := skipped
	if os.Geteuid() == 0 {
		unlessRoot = nil
	}
	for _, tc := range []struct {
		name, build, file string
		create            func(file string) error
		warnings          []string
		refusals          []string
	}{
		{"link to a directory", "", "conf.yaml", link("."), nil, nil},
		{"dangling link", "", "conf.yaml", link("missing"), nil, nil},
		{"named pipe", "", "conf.yaml", pipe, nil, nil},
		{"link to itself", "", "conf.yaml", link("conf.yaml"), skipped, nil},
		{"no permission", "", "conf.yaml", locked, unlessRoot, nil},
		{"listed by another rule", "filegroup(name = \"config\", srcs = [\"conf.yaml\"])\n", "conf.yaml", link("conf.yaml"), skipped, nil},
		{"listed by a library", "kubernetes_library(name = \"kubernetes\", srcs = [\"conf.yaml\"])\n", "conf.yaml", link("conf.yaml"), nil, []string{"ownership: pkg/demo: read conf.yaml: "}},
		{"unfollowable link listed by a library", "kubernetes_library(name = \"kubernetes\", srcs = [\"conf.yaml\"])\n", "conf.yaml", intoLocked, nil, []string{"ownership: pkg/demo: read conf.yaml: "}},
		{"named pipe listed by a library", "kubernetes_library(name = \"kubernetes\", srcs = [\"conf.yaml\"])\n", "conf.yaml", pipe, nil, []string{"ownership: pkg/demo: read conf.yaml: "}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "pkg/demo", map[string]string{"pkg/demo/BUILD.bazel": tc.build}, []string{tc.file})
			if err := tc.create(filepath.Join(args.Dir, tc.file)); err != nil {
				t.Fatal(err)
			}
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			lang := NewLanguage()
			warnings := captureStderr(t, func() { lang.GenerateRules(args) })
			fixture.WantRefusals(t, lang, tc.refusals)
			fixture.WantMessages(t, warnings, tc.warnings)
		})
	}
}

func TestLeftoversSkipAFolderThatCannotBeRead(t *testing.T) {
	args := fixture.Args(t, "pkg", map[string]string{"pkg/BUILD.bazel": "", "pkg/open/notes.md": ""}, nil)
	if err := os.Mkdir(filepath.Join(args.Dir, "shut"), 0); err != nil {
		t.Fatal(err)
	}
	file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, nil)
	if err != nil {
		t.Fatal(err)
	}
	args.File = file
	want := []string{"ownership: skipped pkg/shut: "}
	if os.Geteuid() == 0 {
		want = nil
	}
	lang := NewLanguage()
	var notes []string
	warnings := captureStderr(t, func() {
		for _, r := range fixture.GenerateAndFinish(lang, args).Gen {
			if r.Name() == "markdown_files" {
				notes = r.AttrStrings("srcs")
			}
		}
	})
	fixture.WantRefusals(t, lang, nil)
	fixture.WantMessages(t, warnings, want)
	if !slices.Equal(notes, []string{"open/notes.md"}) {
		t.Errorf("markdown_files lists %q, want the note of the readable folder", notes)
	}
}
