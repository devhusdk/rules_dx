package common

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const (
	gitIndexHeader   = 12
	gitEntryStat     = 40
	gitEntryExtended = 0x4000
	gitEntryNameMask = 0x0fff
)

var errGitIndex = errors.New("this is not a Git index that Gazelle can read")

type gitTracked struct {
	files   map[string]bool
	folders map[string]bool
}

func (t gitTracked) has(rel string, dir bool) bool {
	if dir {
		return t.folders[rel]
	}
	return t.files[rel]
}

func trackedByGit(c *config.Config, languageName string, fail FailFunc) gitTracked {
	return Cached(c, "gittracked", "", func() gitTracked {
		tracked := gitTracked{files: map[string]bool{}, folders: map[string]bool{}}
		names, prefix, err := readGitTracked(c.RepoRoot)
		if err != nil {
			FailRead(fail, languageName, "", ".git", err)
		}
		for _, name := range names {
			rel, inside := strings.CutPrefix(name, prefix)
			if !inside {
				continue
			}
			tracked.files[rel] = true
			for dir := path.Dir(rel); dir != "." && !tracked.folders[dir]; dir = path.Dir(dir) {
				tracked.folders[dir] = true
			}
		}
		return tracked
	})
}

func readGitTracked(root string) ([]string, string, error) {
	for dir := root; ; dir = filepath.Dir(dir) {
		dotGit := filepath.Join(dir, ".git")
		info, err := os.Stat(dotGit)
		switch {
		case errors.Is(err, fs.ErrNotExist):
			if filepath.Dir(dir) == dir {
				return nil, "", nil
			}
			continue
		case err != nil:
			return nil, "", err
		}
		prefix, err := filepath.Rel(dir, root)
		if err != nil {
			return nil, "", err
		}
		if prefix = filepath.ToSlash(prefix) + "/"; prefix == "./" {
			prefix = ""
		}
		if !info.IsDir() {
			if dotGit, err = linkedGitDir(dotGit); err != nil {
				return nil, "", err
			}
		}
		names, err := readGitIndex(dotGit)
		return names, prefix, err
	}
}

func linkedGitDir(file string) (string, error) {
	content, err := os.ReadFile(file)
	if err != nil {
		return "", err
	}
	target, found := strings.CutPrefix(strings.TrimSpace(string(content)), "gitdir: ")
	if !found {
		return "", errGitIndex
	}
	return besideGit(filepath.Dir(file), target), nil
}

func besideGit(dir, target string) string {
	if filepath.IsAbs(target) {
		return target
	}
	return filepath.Join(dir, target)
}

func gitHashSize(gitDir string) (int, error) {
	common, err := ReadOptional(filepath.Join(gitDir, "commondir"))
	if err != nil {
		return 0, err
	}
	if common != nil {
		gitDir = besideGit(gitDir, strings.TrimSpace(string(common)))
	}
	settings, err := ReadOptional(filepath.Join(gitDir, "config"))
	if err != nil {
		return 0, err
	}
	for line := range strings.SplitSeq(strings.ToLower(string(settings)), "\n") {
		key, value, _ := strings.Cut(line, "=")
		if strings.TrimSpace(key) == "objectformat" && strings.TrimSpace(value) == "sha256" {
			return 32, nil
		}
	}
	return 20, nil
}

func readGitIndex(gitDir string) ([]string, error) {
	content, err := ReadOptional(filepath.Join(gitDir, "index"))
	if err != nil || content == nil {
		return nil, err
	}
	hashSize, err := gitHashSize(gitDir)
	if err != nil {
		return nil, err
	}
	return parseGitIndex(content, hashSize)
}

func parseGitIndex(content []byte, hashSize int) ([]string, error) {
	if len(content) < gitIndexHeader+hashSize || string(content[:4]) != "DIRC" {
		return nil, errGitIndex
	}
	version := binary.BigEndian.Uint32(content[4:8])
	if version < 2 || version > 4 {
		return nil, errGitIndex
	}
	count := binary.BigEndian.Uint32(content[8:gitIndexHeader])
	rest := content[gitIndexHeader : len(content)-hashSize]
	var names []string
	var previous string
	for range count {
		fixed := gitEntryStat + hashSize + 2
		if len(rest) < fixed {
			return nil, errGitIndex
		}
		flags := binary.BigEndian.Uint16(rest[fixed-2 : fixed])
		if flags&gitEntryExtended != 0 {
			fixed += 2
		}
		keep := 0
		at := fixed
		if version == 4 {
			strip, width := gitVarint(rest[min(at, len(rest)):])
			if width == 0 || strip > len(previous) {
				return nil, errGitIndex
			}
			keep, at = len(previous)-strip, at+width
		}
		end := bytes.IndexByte(rest[min(at, len(rest)):], 0)
		if end < 0 || (version != 4 && int(flags&gitEntryNameMask) != min(end, gitEntryNameMask)) {
			return nil, errGitIndex
		}
		previous = previous[:keep] + string(rest[at:at+end])
		names = append(names, previous)
		size := at + end + 1
		if version != 4 {
			size = (at + end + 8) &^ 7
		}
		if len(rest) < size {
			return nil, errGitIndex
		}
		rest = rest[size:]
	}
	for len(rest) >= 8 {
		if string(rest[:4]) == "link" {
			return nil, errors.New("split Git index, which Gazelle cannot read; run git update-index --no-split-index")
		}
		size := int(binary.BigEndian.Uint32(rest[4:8]))
		if size > len(rest)-8 {
			return nil, errGitIndex
		}
		rest = rest[8+size:]
	}
	return names, nil
}

func gitVarint(data []byte) (int, int) {
	value := 0
	for i, b := range data {
		if i > 3 {
			break
		}
		value = value<<7 | int(b&0x7f)
		if b&0x80 == 0 {
			return value, i + 1
		}
		value++
	}
	return 0, 0
}
