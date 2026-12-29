package kotlin

import (
	"errors"
	"io/fs"
	"log"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const gradleKotlinScript = "build.gradle.kts"

var (
	sourceSetHeader = regexp.MustCompile(`^(?:va[lr]\s+(\w+)\s+by\s+(?:getting|creating)|(?:named|getByName|create|register|maybeCreate)\(\s*"(\w+)"\s*\)|(\w+))\s*$`)
	addedSourceDirs = regexp.MustCompile(`^(?:kotlin|java)\.srcDirs?\(`)
	quoted          = regexp.MustCompile(`"([^"$]*)"`)
)

func testSetFolders(c *config.Config, srcFolder string) []string {
	return common.Cached(c, "kotlinaddedsources", srcFolder, func() []string {
		script := path.Join(path.Dir(srcFolder), gradleKotlinScript)
		content, err := os.ReadFile(filepath.Join(c.RepoRoot, filepath.FromSlash(script)))
		if errors.Is(err, fs.ErrNotExist) {
			return nil
		}
		if err != nil {
			log.Fatalf("kotlin: read %s: %v", script, err)
		}
		var folders []string
		for _, dir := range testSourceDirs(content) {
			parts := strings.Split(path.Clean(dir), "/")
			if len(parts) == 3 && parts[0] == "src" && parts[2] == languageName {
				folders = append(folders, parts[1])
			}
		}
		slices.Sort(folders)
		return slices.Compact(folders)
	})
}

func testSourceDirs(content []byte) []string {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	var dirs []string
	var visit func(node *treesitter.Node, set string)
	visit = func(node *treesitter.Node, set string) {
		switch tree.Type(node) {
		case "call_expression":
			text := tree.Text(node)
			if addedSourceDirs.MatchString(text) && jvmTestSet(set) {
				for _, literal := range quoted.FindAllStringSubmatch(text, -1) {
					dirs = append(dirs, literal[1])
				}
			}
			set = declaredSet(text, set)
		case "property_declaration":
			set = declaredSet(tree.Text(node), set)
		}
		for _, child := range node.Children() {
			visit(child, set)
		}
	}
	if tree.Root != nil {
		visit(tree.Root, "")
	}
	return dirs
}

func declaredSet(text, outer string) string {
	header, _, block := strings.Cut(text, "{")
	if !block {
		return outer
	}
	found := sourceSetHeader.FindStringSubmatch(strings.TrimSpace(header))
	if found == nil {
		return outer
	}
	name := found[1] + found[2] + found[3]
	if strings.HasSuffix(name, "Main") || strings.HasSuffix(name, "Test") {
		return name
	}
	return outer
}
