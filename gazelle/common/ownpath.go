package common

import (
	"bytes"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
)

const ownershipIndex = "ownership"

const SelfPath = "\x00"

const workingDir = "\x01"

func IsFolderPath(p string) bool { return path.Base(p) == "." || path.Base(p) == ".." }

func ParentPath(p string) string { return path.Join(p, "..") }

func PackageOf(c *config.Config, file, from string) (pkg, name string) {
	for dir := range Parents(file) {
		if dir == from || IsPackage(c, dir) {
			return dir, strings.TrimPrefix(strings.TrimPrefix(file, dir), "/")
		}
	}
	return "", file
}

func IsReadableData(c *config.Config, file, languageName string, fail FailFunc) bool {
	return !strings.HasPrefix(file, "../") && !strings.Contains(file, SelfPath) &&
		!strings.ContainsFunc(file, func(r rune) bool { return r == ':' || r == '\\' || r < ' ' || r == 0x7f }) &&
		!slices.Contains(c.ValidBuildFileNames, path.Base(file)) &&
		IsFile(c, file) && !Excluded(c, file) && !GitIgnored(c, file, false, languageName, fail)
}

func HolderLabel(c *config.Config, ix *resolve.RuleIndex, file string, from label.Label) (string, bool) {
	holders := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: ownershipIndex, Imp: file}, ownershipIndex)
	if len(holders) == 0 {
		NoticeSkippedFile(file, "is not in the data of "+label.New("", from.Pkg, from.Name).String()+", which reads it: it is in another package; add a target that lists it to data")
		return "", false
	}
	return holders[0].Label.Rel(from.Repo, from.Pkg).String(), true
}

var jsOwnPathWords = [][]byte{[]byte("__dirname"), []byte("__filename"), []byte("import.meta"), []byte("process.cwd")}

func JSOwnPaths(content []byte) []string { return jsOwnPaths(content, true) }

func jsOwnPaths(content []byte, urls bool) []string {
	if !slices.ContainsFunc(jsOwnPathWords, func(word []byte) bool { return bytes.Contains(content, word) }) {
		return nil
	}
	tree, lang := parseJS(content)
	defer tree.Release()
	if tree.Root == nil {
		return nil
	}
	e := &jsPaths{lang: lang, src: content, bound: jsBindings(tree.Root, lang, content), seen: make(map[string]bool)}
	var paths []string
	var visit func(n *ts.Node)
	visit = func(n *ts.Node) {
		if found, ok := e.eval(n); ok {
			if !IsFolderPath(found) && found != workingDir && !strings.Contains(found, SelfPath) && (urls || !e.bareURL(n)) && !startsWorker(n, content, lang) {
				paths = append(paths, found)
			}
			return
		}
		for _, c := range n.Children() {
			visit(c)
		}
	}
	visit(tree.Root)
	slices.Sort(paths)
	return slices.Compact(paths)
}

type jsPaths struct {
	lang  *ts.Language
	src   []byte
	bound map[string]*ts.Node
	seen  map[string]bool
}

func (e *jsPaths) bareURL(n *ts.Node) bool {
	switch n.Type(e.lang) {
	case "new_expression":
		return true
	case "member_expression":
		object := n.ChildByFieldName("object", e.lang)
		return object != nil && e.bareURL(object)
	case "call_expression":
		args := e.args(n)
		return len(args) == 1 && e.bareURL(args[0])
	}
	return false
}

func jsBindings(root *ts.Node, lang *ts.Language, src []byte) map[string]*ts.Node {
	values, count := make(map[string]*ts.Node), make(map[string]int)
	var visit func(n *ts.Node)
	visit = func(n *ts.Node) {
		if n.Type(lang) == "variable_declarator" {
			if name := n.ChildByFieldName("name", lang); name != nil && name.Type(lang) == "identifier" {
				text := treesitter.Text(name, src)
				count[text]++
				values[text] = n.ChildByFieldName("value", lang)
				if parent := n.Parent(); parent == nil || !strings.HasPrefix(treesitter.Text(parent, src), "const") {
					values[text] = nil
				}
			}
		}
		for _, c := range n.Children() {
			visit(c)
		}
	}
	visit(root)
	for name, n := range count {
		if n > 1 {
			values[name] = nil
		}
	}
	return values
}

func (e *jsPaths) text(n *ts.Node) string { return treesitter.Text(n, e.src) }

func (e *jsPaths) literal(n *ts.Node) (string, bool) {
	if !literalText(n, e.lang) {
		return "", false
	}
	text, _, ok := parseQuoted(e.src, int(n.StartByte()))
	return text, ok
}

func (e *jsPaths) args(n *ts.Node) []*ts.Node {
	list := n.ChildByFieldName("arguments", e.lang)
	if list == nil || list.Type(e.lang) != "arguments" {
		return nil
	}
	var args []*ts.Node
	for i := range list.NamedChildCount() {
		if c := list.NamedChild(i); c.Type(e.lang) != "comment" {
			args = append(args, c)
		}
	}
	return args
}

func (e *jsPaths) eval(n *ts.Node) (string, bool) {
	switch n.Type(e.lang) {
	case "identifier":
		return e.name(e.text(n))
	case "member_expression":
		switch e.text(n) {
		case "import.meta.dirname":
			return ".", true
		case "import.meta.filename", "import.meta.url":
			return SelfPath, true
		}
		object, property := n.ChildByFieldName("object", e.lang), n.ChildByFieldName("property", e.lang)
		if object != nil && property != nil && slices.Contains([]string{"pathname", "href"}, e.text(property)) && object.Type(e.lang) == "new_expression" {
			return e.eval(object)
		}
	case "parenthesized_expression", "as_expression", "non_null_expression":
		if inner := firstNamed(n, e.lang); inner != nil {
			return e.eval(inner)
		}
	case "call_expression":
		return e.call(n)
	case "new_expression":
		constructor, args := n.ChildByFieldName("constructor", e.lang), e.args(n)
		if constructor == nil || e.text(constructor) != "URL" || len(args) != 2 || e.text(args[1]) != moduleURLBase {
			return "", false
		}
		spec, ok := e.literal(args[0])
		if !ok || strings.HasPrefix(spec, "/") || strings.ContainsAny(spec, ":?#") {
			return "", false
		}
		return path.Join(".", spec), true
	case "binary_expression":
		left, right := n.ChildByFieldName("left", e.lang), n.ChildByFieldName("right", e.lang)
		operator := n.ChildByFieldName("operator", e.lang)
		if left == nil || right == nil || operator == nil || e.text(operator) != "+" {
			return "", false
		}
		folder, ok := e.eval(left)
		tail, literal := e.literal(right)
		if !ok || !literal || !strings.HasPrefix(tail, "/") {
			return "", false
		}
		return path.Join(folder, tail), true
	case "template_string":
		text := strings.Trim(e.text(n), "`")
		if !strings.HasPrefix(text, "${") || n.NamedChildCount() == 0 {
			return "", false
		}
		for i := range n.NamedChildCount() {
			c := n.NamedChild(i)
			if c.Type(e.lang) != "template_substitution" {
				continue
			}
			inner := firstNamed(c, e.lang)
			tail := string(e.src[c.EndByte() : n.EndByte()-1])
			if inner == nil || c.StartByte() != n.StartByte()+1 || !strings.HasPrefix(tail, "/") || strings.ContainsAny(tail, `\$`) {
				return "", false
			}
			folder, ok := e.eval(inner)
			return path.Join(folder, tail), ok
		}
	}
	return "", false
}

func (e *jsPaths) name(name string) (string, bool) {
	if value, declared := e.bound[name]; declared {
		if value == nil || e.seen[name] {
			return "", false
		}
		e.seen[name] = true
		defer delete(e.seen, name)
		return e.eval(value)
	}
	switch name {
	case "__dirname":
		return ".", true
	case "__filename":
		return SelfPath, true
	}
	return "", false
}

func (e *jsPaths) call(n *ts.Node) (string, bool) {
	function, args := n.ChildByFieldName("function", e.lang), e.args(n)
	if function != nil && len(args) == 0 && e.text(function) == "process.cwd" {
		return workingDir, true
	}
	if function == nil || len(args) == 0 {
		return "", false
	}
	first, ok := e.eval(args[0])
	if !ok {
		return "", false
	}
	switch e.text(function) {
	case "fileURLToPath", "url.fileURLToPath", "String":
		return first, len(args) == 1
	case "dirname", "path.dirname":
		return ParentPath(first), len(args) == 1
	case "join", "path.join", "path.posix.join", "resolve", "path.resolve", "path.posix.resolve":
		parts := []string{first}
		for _, arg := range args[1:] {
			part, literal := e.literal(arg)
			if !literal || strings.HasPrefix(part, "/") {
				return "", false
			}
			parts = append(parts, part)
		}
		return path.Join(parts...), true
	}
	return "", false
}
