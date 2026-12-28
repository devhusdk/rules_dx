package ruby

import (
	"errors"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
)

const thisFile = "__this_file__"

func referencedPatterns(content []byte) []string {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	var globs, files []string
	requiresValue := false
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if pattern, ok := globPattern(tree, n); ok {
			globs = append(globs, pattern)
		}
		if file, ok := filePath(tree, n); ok {
			files = append(files, file)
		}
		requiresValue = requiresValue || requiresVariable(tree, n)
		return true
	})
	if !requiresValue {
		return files
	}
	return append(files, globs...)
}

func filePath(tree *treesitter.Tree, n *treesitter.Node) (string, bool) {
	switch tree.Type(n) {
	case "call", "method_call", "string":
		value, anchored := pathValue(tree, n)
		return value, anchored && path.Ext(value) == ".rb" && !strings.ContainsAny(value, "*?")
	}
	return "", false
}

func requiresVariable(tree *treesitter.Tree, n *treesitter.Node) bool {
	method, _, args := methodCall(tree, n)
	return method == "require" && len(args) == 1 && tree.Type(args[0]) == "identifier"
}

func methodCall(tree *treesitter.Tree, n *treesitter.Node) (name, receiver string, args []*treesitter.Node) {
	if kind := tree.Type(n); kind != "call" && kind != "method_call" {
		return "", "", nil
	}
	for _, c := range n.Children() {
		switch tree.Type(c) {
		case "argument_list":
			for _, a := range c.Children() {
				if a.IsNamed() {
					args = append(args, a)
				}
			}
		case ".":
			receiver, name = name, ""
		case "identifier", "constant", "scope_resolution":
			name = strings.TrimPrefix(tree.Text(c), "::")
		}
	}
	return name, receiver, args
}

func globPattern(tree *treesitter.Tree, n *treesitter.Node) (string, bool) {
	var args []*treesitter.Node
	if tree.Type(n) == "element_reference" {
		kids := n.Children()
		if len(kids) == 0 || strings.TrimPrefix(tree.Text(kids[0]), "::") != "Dir" {
			return "", false
		}
		for _, c := range kids[1:] {
			if c.IsNamed() {
				args = append(args, c)
			}
		}
	} else if method, receiver, called := methodCall(tree, n); method == "glob" && receiver == "Dir" {
		args = called
	}
	if len(args) == 0 {
		return "", false
	}
	pattern, anchored := pathValue(tree, args[0])
	return pattern, anchored && path.Ext(pattern) == ".rb" && strings.Contains(pattern, "*")
}

func pathValue(tree *treesitter.Tree, n *treesitter.Node) (value string, anchored bool) {
	switch {
	case tree.Type(n) == "string":
		return stringPath(tree, n)
	case tree.Text(n) == "__dir__":
		return ".", true
	case tree.Text(n) == "__FILE__":
		return thisFile, true
	}
	method, receiver, args := methodCall(tree, n)
	switch {
	case receiver != "File" || len(args) == 0:
	case method == "dirname":
		if value, anchored = pathValue(tree, args[0]); value == thisFile {
			return ".", anchored
		}
	case method == "expand_path" && len(args) == 2:
		base, baseAnchored := pathValue(tree, args[1])
		relative, _ := pathValue(tree, args[0])
		return path.Join(base, relative), baseAnchored && relative != ""
	case method == "join":
		var parts []string
		for i, a := range args {
			part, partAnchored := pathValue(tree, a)
			if part == "" {
				return "", false
			}
			anchored = anchored || i == 0 && partAnchored
			parts = append(parts, part)
		}
		return path.Join(parts...), anchored
	}
	return "", false
}

func stringPath(tree *treesitter.Tree, n *treesitter.Node) (value string, anchored bool) {
	var out strings.Builder
	for _, c := range n.Children() {
		switch tree.Type(c) {
		case "string_content":
			out.WriteString(tree.Text(c))
		case "interpolation":
			inner := slices.DeleteFunc(slices.Clone(c.Children()), func(k *treesitter.Node) bool { return !k.IsNamed() })
			if out.Len() > 0 || len(inner) != 1 {
				return "", false
			}
			dir, ok := pathValue(tree, inner[0])
			if !ok || dir == thisFile {
				return "", false
			}
			anchored = true
			out.WriteString(dir)
		case "\"", "'":
		default:
			return "", false
		}
	}
	return out.String(), anchored
}

var globTokens = regexp.MustCompile(`\*\*/|\*|\?|[^*?]+`)

func globRegexp(pattern string) *regexp.Regexp {
	expression := globTokens.ReplaceAllStringFunc(pattern, func(token string) string {
		switch token {
		case "**/":
			return "(?:[^/]*/)*"
		case "*":
			return "[^/]*"
		case "?":
			return "[^/]"
		}
		return regexp.QuoteMeta(token)
	})
	return regexp.MustCompile("^" + expression + "$")
}

func matchingFiles(root fs.FS, pattern string) ([]string, error) {
	wildcard := strings.IndexAny(pattern, "*?")
	if wildcard < 0 {
		info, err := fs.Stat(root, pattern)
		if errors.Is(err, fs.ErrNotExist) || err == nil && info.IsDir() {
			return nil, nil
		}
		return []string{pattern}, err
	}
	matches := globRegexp(pattern)
	var files []string
	err := fs.WalkDir(root, path.Clean(pattern[:strings.LastIndex(pattern[:wildcard], "/")+1]), func(name string, entry fs.DirEntry, err error) error {
		if err == nil && !entry.IsDir() && matches.MatchString(name) {
			files = append(files, name)
		}
		return err
	})
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	return files, err
}

func referencedImports(repoRoot, pkg, dir string, content []byte) ([]string, error) {
	root := os.DirFS(filepath.Clean(repoRoot))
	var imports []string
	for _, reference := range referencedPatterns(content) {
		pattern := path.Join(dir, reference)
		if pattern == ".." || strings.HasPrefix(pattern, "../") {
			continue
		}
		files, err := matchingFiles(root, pattern)
		if err != nil {
			return nil, err
		}
		for _, name := range files {
			if file := strings.TrimSuffix(name, ".rb"); path.Dir(file) != path.Clean(pkg) {
				imports = append(imports, "//"+file)
			}
		}
	}
	return imports, nil
}
