package ruby

import (
	"maps"
	"path"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/ruby"
)

var grammar = sync.OnceValue(func() *ts.Language { return ruby.Language() })

func Parse(content []byte, rel string) common.ParsedSource { return parseIn(content, rel, rel) }

func parseIn(content []byte, pkg, dir string) common.ParsedSource {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	return common.ParsedSource{Main: treeDefinesMain(tree), Imports: treeImports(tree, pkg, dir)}
}

func treeImports(tree *treesitter.Tree, pkg, dir string) []string {
	set := make(map[string]struct{})
	var visit func(n *treesitter.Node) bool
	visit = func(n *treesitter.Node) bool {
		if first := loadErrorGuard(tree, n); first >= 0 {
			for _, c := range n.Children()[first:] {
				tree.Walk(c, visit)
			}
			return false
		}
		kind := tree.Type(n)
		if kind != "call" && kind != "method_call" {
			return true
		}
		name, req, ok := requireCall(tree, n)
		if !ok {
			return true
		}
		if name == "require_relative" {
			if id := relativeImport(pkg, dir, req); id != "" {
				set[id] = struct{}{}
			}
		} else if !strings.HasPrefix(req, ".") {
			if id := normalizeImport(req); id != "" {
				set[id] = struct{}{}
			}
		}
		return true
	}
	tree.Walk(tree.Root, visit)
	return slices.Sorted(maps.Keys(set))
}

func requiredFiles(content []byte, rel string) []string {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	var files []string
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if kind := tree.Type(n); kind != "call" && kind != "method_call" {
			return true
		}
		name, req, ok := requireCall(tree, n)
		switch {
		case !ok:
		case name == "require_relative":
			files = append(files, "//"+path.Join(rel, strings.TrimSuffix(req, ".rb")))
		default:
			files = append(files, normalizeImport(req))
		}
		return true
	})
	return files
}

func requiredSiblings(content []byte, rel string) map[string]string {
	siblings := make(map[string]string)
	for _, id := range requiredFiles(content, rel) {
		if file, inRepo := strings.CutPrefix(id, "//"); inRepo && path.Dir(file) == path.Join(".", rel) {
			siblings[path.Base(file)+".rb"] = id
		}
	}
	return siblings
}

var loadErrorRescuers = map[string]bool{"LoadError": true, "ScriptError": true, "Exception": true}

func loadErrorGuard(tree *treesitter.Tree, n *treesitter.Node) int {
	first := -1
	guarded := false
	for i, c := range n.Children() {
		if !c.IsNamed() || tree.Type(c) != "rescue" {
			continue
		}
		if first < 0 {
			first = i
		}
		for _, e := range c.Children() {
			if tree.Type(e) != "exceptions" {
				continue
			}
			for _, class := range e.Children() {
				guarded = guarded || loadErrorRescuers[strings.TrimPrefix(tree.Text(class), "::")]
			}
		}
	}
	if !guarded {
		return -1
	}
	return first
}

func requireCall(tree *treesitter.Tree, n *treesitter.Node) (name, spec string, ok bool) {
	kids := n.Children()
	if len(kids) > 3 && strings.TrimPrefix(tree.Text(kids[0]), "::") == "Kernel" && tree.Text(kids[1]) == "." {
		kids = kids[2:]
	}
	if len(kids) < 2 || tree.Type(kids[0]) != "identifier" {
		return "", "", false
	}
	name = tree.Text(kids[0])
	if name != "require" && name != "require_relative" && name != "autoload" {
		return "", "", false
	}
	var args *treesitter.Node
	for _, c := range kids[1:] {
		if tree.Type(c) == "argument_list" {
			args = c
		}
	}
	if args == nil || name == "autoload" && tree.FirstChild(args, "simple_symbol") == nil {
		return "", "", false
	}
	for _, a := range args.Children() {
		if tree.Type(a) != "string" {
			continue
		}
		var parts []string
		for _, c := range a.Children() {
			switch tree.Type(c) {
			case "string_content":
				parts = append(parts, tree.Text(c))
			case "\"", "'":
			default:
				return "", "", false
			}
		}
		spec = strings.TrimSpace(strings.Join(parts, ""))
		return name, spec, spec != ""
	}
	return "", "", false
}

func relativeImport(pkg, dir, spec string) string {
	if strings.HasPrefix(spec, "/") {
		return ""
	}
	id := path.Clean(path.Join(dir, strings.TrimSuffix(spec, ".rb")))
	if id == "." || id == ".." || strings.HasPrefix(id, "../") || path.Dir(id) == path.Clean(pkg) {
		return ""
	}
	return "//" + id
}

func normalizeImport(req string) string {
	req = strings.TrimSpace(req)
	req = strings.TrimSuffix(req, ".rb")
	return strings.TrimSuffix(req, ".so")
}

var programNames = map[string]bool{"$0": true, "$PROGRAM_NAME": true}

func treeDefinesMain(tree *treesitter.Tree) bool {
	found := false
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if found {
			return false
		}
		if tree.Type(n) != "binary" {
			return true
		}
		var parts []string
		for _, c := range n.Children() {
			parts = append(parts, tree.Text(c))
		}
		found = len(parts) == 3 && parts[1] == "==" &&
			(parts[0] == "__FILE__" && programNames[parts[2]] || programNames[parts[0]] && parts[2] == "__FILE__")
		return !found
	})
	return found
}
