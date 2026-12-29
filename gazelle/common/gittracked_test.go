package common

import (
	"encoding/binary"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"

	"github.com/devhusdk/rules_dx/gazelle/common/treetest"
)

func gitIndex(version uint32, names ...string) string {
	out := []byte("DIRC")
	out = binary.BigEndian.AppendUint32(out, version)
	out = binary.BigEndian.AppendUint32(out, uint32(len(names)))
	previous := ""
	for _, name := range names {
		start := len(out)
		out = append(out, make([]byte, 60)...)
		out = binary.BigEndian.AppendUint16(out, uint16(len(name)))
		if version == 4 {
			out = append(out, byte(len(previous)))
			out = append(append(out, name...), 0)
			previous = name
			continue
		}
		out = append(out, name...)
		out = append(out, make([]byte, 8-(len(out)-start)%8)...)
	}
	return string(append(out, make([]byte, 20)...))
}

func TestGitTrackedFilesAreNotIgnored(t *testing.T) {
	names := []string{"ws/.hidden", "ws/.test/hidden.txt", "ws/kept.txt"}
	for _, tc := range []struct {
		name  string
		files map[string]string
	}{
		{"version 2", map[string]string{".git/index": gitIndex(2, names...)}},
		{"version 4", map[string]string{".git/index": gitIndex(4, names...)}},
		{"linked worktree", map[string]string{".git": "gitdir: store/tree\n", "store/tree/index": gitIndex(2, names...)}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			treetest.Write(t, root, tc.files)
			treetest.Write(t, root, map[string]string{"ws/.gitignore": ".*\n"})
			c := &config.Config{RepoRoot: root + "/ws", Exts: map[string]any{}}
			for _, want := range []struct {
				rel          string
				dir, ignored bool
			}{
				{".hidden", false, false},
				{".other", false, true},
				{".test", true, false},
				{".test/hidden.txt", false, false},
				{".test/local.txt", false, true},
				{".cache", true, true},
			} {
				got := GitIgnored(c, want.rel, want.dir, "test", func(_ PackageRef, format string, args ...any) {
					t.Errorf(format, args...)
				})
				if got != want.ignored {
					t.Errorf("%q: got %v, want %v", want.rel, got, want.ignored)
				}
			}
		})
	}
}

func TestUnreadableGitIndexIsReported(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, root, map[string]string{".gitignore": ".*\n", ".git/index": strings.Repeat("x", 64)})
	c := &config.Config{RepoRoot: root, Exts: map[string]any{}}
	reported := 0
	GitIgnored(c, ".hidden", false, "test", func(PackageRef, string, ...any) { reported++ })
	if reported == 0 {
		t.Error("an unreadable index was taken as no tracked files")
	}
}
