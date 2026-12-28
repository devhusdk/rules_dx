package lua

import (
	"io/fs"
	"os"
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

var builtinRoots = []string{"src", "lua"}

type rockModules struct {
	found bool
	paths map[string]string
}

func readRockspecs(repoRoot string) (rockModules, error) {
	read := rockModules{paths: map[string]string{}}
	names, err := fs.Glob(os.DirFS(repoRoot), common.ManifestName("luarocks"))
	if err != nil {
		return read, err
	}
	for _, name := range names {
		content, readErr := os.ReadFile(path.Join(repoRoot, name))
		if readErr != nil {
			return read, readErr
		}
		read.found = true
		addModules(content, read.paths)
	}
	return read, nil
}

func addModules(content []byte, paths map[string]string) {
	tree := treesitter.Parse(grammar(), common.StripBOM(content))
	defer tree.Release()
	if tree.Root == nil {
		return
	}
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if tree.Type(n) != "field" {
			return true
		}
		kids := n.Children()
		if len(kids) != 3 || tree.Text(kids[0]) != "modules" || tree.Type(kids[2]) != "table_constructor" {
			return true
		}
		for _, entry := range kids[2].Children() {
			if tree.Type(entry) != "field" {
				continue
			}
			addModule(tree, entry.Children(), paths)
		}
		return false
	})
}

func addModule(tree *treesitter.Tree, parts []*treesitter.Node, paths map[string]string) {
	var module string
	switch {
	case len(parts) == 3 && tree.Type(parts[0]) == "identifier":
		module = tree.Text(parts[0])
	case len(parts) == 5 && tree.Type(parts[1]) == "string":
		module, _ = stringText(tree, parts[1])
	}
	file, ok := stringText(tree, parts[len(parts)-1])
	if module != "" && ok {
		paths[path.Clean(file)] = module
	}
}

func (m rockModules) root(full string) string {
	if module, ok := m.paths[full]; ok {
		return rootBefore(full, module)
	}
	first, _, nested := strings.Cut(full, "/")
	if !nested {
		return ""
	}
	if len(m.paths) == 0 {
		if m.found && slices.Contains(builtinRoots, first) {
			return first
		}
		return ""
	}
	longest := ""
	for file, module := range m.paths {
		if root := rootBefore(file, module); len(root) > len(longest) && strings.HasPrefix(full, root+"/") {
			longest = root
		}
	}
	return longest
}

func rootBefore(file, module string) string {
	stem := strings.ReplaceAll(module, ".", "/")
	for _, tail := range []string{"/" + stem + sourceExt, "/" + stem + "/init" + sourceExt} {
		if root, ok := strings.CutSuffix(file, tail); ok {
			return root
		}
	}
	return ""
}

func (m rockModules) sharedRoot(pkg string, srcs []string) string {
	shared := ""
	for i, src := range srcs {
		root := m.root(path.Join(pkg, src))
		if root == "" || i > 0 && root != shared {
			return ""
		}
		shared = root
	}
	return shared
}
