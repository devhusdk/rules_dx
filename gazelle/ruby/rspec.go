package ruby

import (
	"errors"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const rspecOptionsFile = ".rspec"

var rspecLoadFolders = []string{"spec", "lib"}

type rspecSetup struct{ args, imports []string }

func rspecRequired(repoRoot, rel string) (rspecSetup, error) {
	for dir := rel; ; dir = path.Dir(dir) {
		if dir == "." {
			dir = ""
		}
		content, err := common.ReadSource(filepath.Join(repoRoot, filepath.FromSlash(dir), rspecOptionsFile))
		if err == nil {
			return rspecOptions(repoRoot, dir, string(content)), nil
		}
		if !errors.Is(err, fs.ErrNotExist) {
			return rspecSetup{}, err
		}
		if dir == "" {
			return rspecSetup{}, nil
		}
	}
}

func rspecOptions(repoRoot, dir, content string) rspecSetup {
	var setup rspecSetup
	words := strings.Fields(content)
	for i := 0; i < len(words); i++ {
		feature, joined := strings.CutPrefix(words[i], "--require=")
		if !joined {
			if words[i] != "--require" && words[i] != "-r" || i+1 == len(words) {
				continue
			}
			i++
			feature = words[i]
		}
		feature = strings.Trim(feature, `"'`)
		if dir != "" && strings.HasPrefix(feature, ".") {
			feature = "./" + path.Join(dir, feature)
		}
		setup.args = append(setup.args, "--require", feature)
		setup.imports = append(setup.imports, rspecImport(repoRoot, dir, feature))
	}
	if len(setup.args) == 0 || dir == "" {
		return setup
	}
	var loadPath []string
	for _, folder := range rspecLoadFolders {
		if joined := path.Join(dir, folder); isDir(repoRoot, joined) {
			loadPath = append(loadPath, "-I", joined)
		}
	}
	setup.args = append(loadPath, setup.args...)
	return setup
}

func rspecImport(repoRoot, dir, feature string) string {
	name := normalizeImport(feature)
	var files []string
	if strings.HasPrefix(name, ".") {
		files = []string{path.Clean(name)}
	} else {
		for _, folder := range rspecLoadFolders {
			files = append(files, path.Join(dir, folder, name))
		}
	}
	for _, file := range files {
		if info, err := os.Stat(filepath.Join(repoRoot, filepath.FromSlash(file)+".rb")); err == nil && info.Mode().IsRegular() {
			return "//" + file
		}
	}
	return name
}

func isDir(repoRoot, rel string) bool {
	info, err := os.Stat(filepath.Join(repoRoot, filepath.FromSlash(rel)))
	return err == nil && info.IsDir()
}
