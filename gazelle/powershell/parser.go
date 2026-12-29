package powershell

import (
	"bytes"
	"maps"
	"path"
	"regexp"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common/broken"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/powershell"
)

var (
	moduleFileRE    = regexp.MustCompile(`(?i)([A-Za-z0-9_][A-Za-z0-9_.\-]*)\.ps[dm]1\b`)
	moduleIdentRE   = regexp.MustCompile(`^[A-Za-z0-9_][A-Za-z0-9_.\-]*$`)
	requiresRE      = regexp.MustCompile(`(?i)^#requires\b`)
	loadsRE         = regexp.MustCompile(`(?i)^(?:(?:import-module|ipmo|using\s+module)\s|[.&]\s)`)
	variablePath    = regexp.MustCompile(`\s\$(?:[\w:]+|\{[\w:]+\})[/\\][\w.*$]`)
	loadsVariable   = regexp.MustCompile(`^\s*[.&]\s*(?:[$(]|"[^"\r\n]*\$)`)
	scriptText      = regexp.MustCompile(`(?i)\[scriptblock\]::create|\binvokescript\b`)
	runsTests       = regexp.MustCompile(`(?i)^\s*invoke-dxpester(?:\s+-path)?[\s:]*`)
	listsFiles      = regexp.MustCompile(`(?i)^\s*(?:get-childitem|gci|ls|dir)\s`)
	recurses        = regexp.MustCompile(`(?i)\s-r(?:ecurse)?\b`)
	underScriptRoot = regexp.MustCompile(`(?i)(?:join-path\s+(?:-path\s+)?\$\{?psscriptroot\}?\s+(?:-childpath\s+)?|\$\{?psscriptroot\}?[/\\])(?:'([^']*)'|"([^"]*)"|([^\s'",;()|]+))`)
	joinPathRE      = regexp.MustCompile(`(?i)^\(\s*join-path\s+(?:-path\s+)?(?:\$psscriptroot|\$\{psscriptroot\})\s+(?:-childpath\s+)?(?:'([^']*)'|"([^"]*)"|([^\s'"()]+))\s*\)`)
)

var grammar = sync.OnceValue(func() *ts.Language { return powershell.Language() })

var importSwitches = map[string]bool{
	"-ascustomobject":       true,
	"-confirm":              true,
	"-debug":                true,
	"-disablenamechecking":  true,
	"-force":                true,
	"-global":               true,
	"-noclobber":            true,
	"-passthru":             true,
	"-skipeditioncheck":     true,
	"-usewindowspowershell": true,
	"-verbose":              true,
	"-whatif":               true,
}

type token struct {
	kind  byte
	text  string
	items []token
}

type Script struct {
	Imports  []string
	Siblings []string
	Computed bool
	Runs     bool
	Folders  []Folder
	Files    []string
}

var fileKeys = map[string]bool{
	"filelist":           true,
	"formatstoprocess":   true,
	"requiredassemblies": true,
	"scriptstoprocess":   true,
	"typestoprocess":     true,
}

type Folder struct {
	Path    string
	Recurse bool
}

func ParseImports(content []byte, manifest bool) []string {
	return ParseScript(content, manifest).Imports
}

func ParseScript(content []byte, manifest bool) Script {
	imports := make(map[string]bool)
	siblings := make(map[string]bool)
	computed, runs, sources := false, false, false
	var folders []Folder
	var files []string
	add := func(names []string) {
		for _, name := range names {
			if name == "" {
				computed = true
			} else {
				imports[name] = true
			}
		}
	}
	scan := func(raw []byte) (failed bool) {
		text := bytes.ReplaceAll(raw, []byte("\r\n"), []byte("\n"))
		tree := treesitter.ParsePartial(grammar(), maskVariablePaths(text))
		defer tree.Release()
		if tree.HasError {
			broken.Note(raw)
		}
		if tree.Root == nil {
			return tree.HasError
		}
		tree.Walk(tree.Root, func(n *treesitter.Node) bool {
			switch tree.Type(n) {
			case "command":
				collectCommand(tree, n, add)
				command := treesitter.Text(n, text)
				run := runsTests.FindString(command)
				runs = runs || run != ""
				if named := scriptTarget(command[len(run):]); run != "" && named != "" {
					siblings[named] = true
				} else if file := siblingScript(command); file != "" {
					siblings[file] = true
				} else if loadsVariable.MatchString(command) {
					computed, sources = true, true
				}
				folders = append(folders, listedFolders(command)...)
			case "comment":
				collectRequires(tree, text, n, add)
			case "hash_entry":
				if !manifest {
					break
				}
				switch key := strings.ToLower(entryKey(tree, n)); {
				case key == "requiredmodules":
					add(valueList(entryValue(tree, n), 0))
				case fileKeys[key]:
					files = append(files, literalValues(entryValue(tree, n))...)
				}
			}
			return true
		})
		return tree.HasError
	}
	if scan(content) {
		for _, statement := range loadStatements(content) {
			scan(statement)
		}
	}
	if !sources {
		folders = nil
	}
	return Script{Folders: folders, Imports: slices.Sorted(maps.Keys(imports)), Siblings: slices.Sorted(maps.Keys(siblings)), Computed: computed || scriptText.Match(content), Runs: runs, Files: files}
}

func loadStatements(content []byte) [][]byte {
	var out [][]byte
	var statement []byte
	closer := ""
	for line := range bytes.SplitSeq(content, []byte("\n")) {
		text := strings.TrimSpace(string(line))
		if closer != "" {
			if strings.Contains(text, closer) && (closer == "#>" || strings.HasPrefix(text, closer)) {
				closer = ""
			}
			continue
		}
		if statement == nil && !loadsRE.MatchString(text) {
			closer = opens(text)
			continue
		}
		joined, continued := strings.CutSuffix(text, "`")
		statement = append(statement, joined+" "...)
		if continued || strings.HasSuffix(text, ",") {
			continue
		}
		out, statement = append(out, statement), nil
	}
	return out
}

func opens(line string) string {
	switch {
	case strings.HasSuffix(line, `@'`):
		return `'@`
	case strings.HasSuffix(line, `@"`):
		return `"@`
	case strings.LastIndex(line, "<#") > strings.LastIndex(line, "#>"):
		return "#>"
	}
	return ""
}

func literalValues(tokens []token) []string {
	var out []string
	for _, t := range tokens {
		switch t.kind {
		case 's', 'd', 'b':
			out = append(out, t.text)
		case 'a':
			out = append(out, literalValues(t.items)...)
		}
	}
	return out
}

func listedFolders(cmd string) []Folder {
	if !listsFiles.MatchString(cmd) {
		return nil
	}
	var out []Folder
	for _, m := range underScriptRoot.FindAllStringSubmatch(cmd, -1) {
		dir := strings.ReplaceAll(m[1]+m[2]+m[3], `\`, "/")
		if last := path.Base(dir); strings.Contains(last, "*") {
			dir = path.Dir(dir)
		}
		dir = path.Clean(dir)
		if dir == "." || dir == ".." || strings.HasPrefix(dir, "../") || strings.HasPrefix(dir, "/") || strings.ContainsAny(dir, "*?$`") {
			continue
		}
		out = append(out, Folder{Path: dir, Recurse: recurses.MatchString(cmd)})
	}
	return out
}

func maskVariablePaths(content []byte) []byte {
	return variablePath.ReplaceAllFunc(content, func(m []byte) []byte {
		masked := slices.Clone(m)
		for i, c := range m[:len(m)-2] {
			if strings.IndexByte("${:}", c) >= 0 {
				masked[i] = '_'
			}
		}
		return masked
	})
}

func siblingScript(cmd string) string {
	cmd = strings.TrimLeft(cmd, " \t")
	if len(cmd) < 2 || (cmd[0] != '.' && cmd[0] != '&') || (cmd[1] != ' ' && cmd[1] != '\t') {
		return ""
	}
	return scriptTarget(strings.TrimLeft(cmd[1:], " \t"))
}

func scriptTarget(target string) string {
	var file string
	if m := joinPathRE.FindStringSubmatch(target); m != nil {
		file = m[1] + m[2] + m[3]
	} else {
		switch {
		case strings.HasPrefix(target, `"`):
			end := strings.IndexByte(target[1:], '"')
			if end < 0 {
				return ""
			}
			target = target[1 : end+1]
		case strings.HasPrefix(target, "'"):
			return ""
		default:
			if end := strings.IndexAny(target, " \t\r\n;|)"); end >= 0 {
				target = target[:end]
			}
		}
		var ok bool
		if file, ok = cutScriptRoot(target); !ok {
			return ""
		}
	}
	if file == "" || strings.ContainsAny(file, `/\$`+"`") || !strings.EqualFold(path.Ext(file), ".ps1") {
		return ""
	}
	return file
}

func cutScriptRoot(target string) (string, bool) {
	for _, root := range []string{"$psscriptroot", "${psscriptroot}"} {
		if len(target) > len(root) && strings.EqualFold(target[:len(root)], root) && (target[len(root)] == '/' || target[len(root)] == '\\') {
			return target[len(root)+1:], true
		}
	}
	return "", false
}

func children(tree *treesitter.Tree, n *treesitter.Node, typ string) []*treesitter.Node {
	var out []*treesitter.Node
	for _, c := range n.Children() {
		if tree.Type(c) == typ {
			out = append(out, c)
		}
	}
	return out
}

func entryKey(tree *treesitter.Tree, n *treesitter.Node) string {
	for _, k := range children(tree, n, "key_expression") {
		return strings.TrimSpace(tree.Text(k))
	}
	return ""
}

func entryValue(tree *treesitter.Tree, n *treesitter.Node) []token {
	var out []token
	for _, v := range children(tree, n, "pipeline") {
		out = append(out, nodeTokens(tree, v)...)
	}
	return out
}

func collectCommand(tree *treesitter.Tree, n *treesitter.Node, add func([]string)) {
	names := children(tree, n, "command_name")
	elems := children(tree, n, "command_elements")
	if len(names) == 0 {
		return
	}
	var args []token
	if len(elems) > 0 {
		args = commandTokens(tree, elems[0])
	}
	switch strings.ToLower(strings.TrimSpace(tree.Text(names[0]))) {
	case "import-module", "ipmo":
		modules := importModuleNames(args)
		if len(modules) == 0 {
			modules = []string{""}
		}
		add(modules)
	case "invoke-expression", "iex":
		add([]string{""})
	case "using":
		if len(args) >= 2 && args[0].kind == 'b' && strings.EqualFold(args[0].text, "module") {
			add(moduleNames(args[1]))
		}
	}
}

func collectRequires(tree *treesitter.Tree, src []byte, n *treesitter.Node, add func([]string)) {
	text := tree.Text(n)
	trimmed := strings.TrimLeft(text, " \t\r\n")
	if !requiresRE.MatchString(trimmed) {
		return
	}
	start := min(int(n.StartByte())+len(text)-len(trimmed), len(src))
	lineStart := bytes.LastIndexByte(src[:start], '\n') + 1
	if len(bytes.TrimSpace(src[lineStart:start])) != 0 {
		return
	}
	line, _, _ := strings.Cut(trimmed, "\n")
	line = strings.TrimRight(line, "\r")
	if !strings.Contains(strings.ToLower(line), "-modules") {
		return
	}
	sub := treesitter.Parse(grammar(), []byte(line[1:]))
	defer sub.Release()
	if sub.Root == nil {
		return
	}
	done := false
	sub.Walk(sub.Root, func(c *treesitter.Node) bool {
		if done || sub.Type(c) != "command" {
			return !done
		}
		elems := children(sub, c, "command_elements")
		if len(elems) == 0 {
			return true
		}
		args := commandTokens(sub, elems[0])
		for i, a := range args {
			if isFlag(a) && strings.EqualFold(a.text, "-modules") {
				add(valueList(args, i+1))
				done = true
				break
			}
		}
		return !done
	})
}

func commandTokens(tree *treesitter.Tree, elems *treesitter.Node) []token {
	var out []token
	merge := false
	last := func() *token { return &out[len(out)-1] }
	for _, c := range elems.Children() {
		if tree.Type(c) == "command_argument_sep" {
			text := tree.Text(c)
			switch {
			case strings.Contains(text, ":") && len(out) > 0 && isFlag(*last()):
				last().text = strings.TrimSuffix(last().text, ":") + ":"
				merge = true
			case text != "":
				merge = false
			}
			continue
		}
		toks := nodeTokens(tree, c)
		if merge && len(toks) > 0 && strings.IndexByte("bsd", toks[0].kind) >= 0 {
			last().text += toks[0].text
			toks = toks[1:]
		}
		out = append(out, toks...)
		merge = len(out) > 0 && isFlag(*last()) && strings.HasSuffix(last().text, ":")
	}
	return out
}

var wrappers = map[string]bool{
	"unary_expression": true, "pipeline": true, "pipeline_chain": true,
	"logical_expression": true, "bitwise_expression": true,
	"comparison_expression": true, "additive_expression": true,
	"multiplicative_expression": true, "format_expression": true,
	"range_expression": true,
}

func nodeTokens(tree *treesitter.Tree, n *treesitter.Node) []token {
	typ := tree.Type(n)
	raw := func() []token { return []token{{kind: 'b', text: strings.TrimSpace(tree.Text(n))}} }
	switch {
	case typ == ",":
		return []token{{kind: ','}}
	case typ == "comment" || typ == "command_argument_sep":
		return nil
	case typ == "generic_token":
		return raw()
	case typ == "command_parameter":
		text := strings.TrimSpace(tree.Text(n))
		for _, c := range n.Children() {
			if tree.Type(c) == ":" && !strings.HasSuffix(text, ":") {
				text += ":"
			}
		}
		return []token{{kind: 'b', text: text}}
	case typ == "string_literal":
		for _, c := range n.Children() {
			if strings.Contains(tree.Type(c), "here") {
				return nil
			}
		}
		text := tree.Text(n)
		kind := byte('d')
		if strings.HasPrefix(text, "'") {
			kind = 's'
		}
		if len(text) >= 2 {
			text = text[1 : len(text)-1]
		}
		return []token{{kind: kind, text: text}}
	case typ == "array_literal_expression" || typ == "statement_list":
		var out []token
		for _, c := range n.Children() {
			out = append(out, nodeTokens(tree, c)...)
		}
		return out
	case typ == "expression_with_unary_operator":
		kids := n.Children()
		if len(kids) > 0 && tree.Type(kids[0]) == "," {
			out := []token{{kind: ','}}
			for _, c := range kids[1:] {
				out = append(out, nodeTokens(tree, c)...)
			}
			return out
		}
		return raw()
	case wrappers[typ]:
		kids := n.Children()
		if len(kids) == 1 {
			return nodeTokens(tree, kids[0])
		}
		return raw()
	case typ == "parenthesized_expression" || typ == "sub_expression":
		return []token{{kind: 'p', text: uncommented(tree, n)}}
	case typ == "array_expression":
		var items []token
		for _, c := range n.Children() {
			items = append(items, nodeTokens(tree, c)...)
		}
		return []token{{kind: 'a', items: items}}
	case typ == "hash_literal_expression":
		name := ""
		for _, body := range children(tree, n, "hash_literal_body") {
			for _, e := range children(tree, body, "hash_entry") {
				if !strings.EqualFold(entryKey(tree, e), "modulename") {
					continue
				}
				if v := entryValue(tree, e); len(v) > 0 && strings.IndexByte("bsd", v[0].kind) >= 0 {
					name = v[0].text
				}
			}
		}
		return []token{{kind: 'b', text: name}}
	}
	return raw()
}

func uncommented(tree *treesitter.Tree, n *treesitter.Node) string {
	buf := []byte(tree.Text(n))
	base := int(n.StartByte())
	tree.Walk(n, func(c *treesitter.Node) bool {
		if tree.Type(c) != "comment" {
			return true
		}
		for k := int(c.StartByte()) - base; k < int(c.EndByte())-base; k++ {
			if k >= 0 && k < len(buf) {
				buf[k] = ' '
			}
		}
		return false
	})
	return string(buf)
}

func isFlag(t token) bool {
	if t.kind != 'b' || len(t.text) < 2 || t.text[0] != '-' {
		return false
	}
	c := t.text[1]
	return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
}

func valueList(args []token, i int) []string {
	var names []string
	for ; i < len(args); i++ {
		if isFlag(args[i]) {
			break
		}
		if args[i].kind == ',' {
			continue
		}
		names = append(names, moduleNames(args[i])...)
		if i+1 >= len(args) || args[i+1].kind != ',' {
			break
		}
	}
	return names
}

func skipValue(args []token, i int) int {
	for i < len(args) && !isFlag(args[i]) {
		if args[i].kind != ',' && (i+1 >= len(args) || args[i+1].kind != ',') {
			return i + 1
		}
		i++
	}
	return i
}

func importModuleNames(args []token) []string {
	var names []string
	positional := false
	for i := 0; i < len(args); {
		t := args[i]
		if !isFlag(t) {
			if !positional {
				names = append(names, valueList(args, i)...)
				positional = true
			}
			i = skipValue(args, i)
			continue
		}
		flag, inline, hasInline := strings.Cut(strings.ToLower(t.text), ":")
		i++
		switch {
		case flag == "-name" || flag == "-fullyqualifiedname":
			if hasInline {
				if inline != "" {
					names = append(names, moduleNames(token{kind: 'b', text: t.text[len(flag)+1:]})...)
					continue
				}
			}
			names = append(names, valueList(args, i)...)
			i = skipValue(args, i)
			positional = true
		case importSwitches[flag] || hasInline:
		default:
			i = skipValue(args, i)
		}
	}
	return names
}

func moduleNames(t token) []string {
	var name string
	switch t.kind {
	case 's', 'd', 'b':
		name = moduleFromPath(t.text)
	case 'p':
		if m := moduleFileRE.FindAllStringSubmatch(t.text, -1); len(m) > 0 {
			name = moduleFromPath(m[len(m)-1][1])
		}
	case 'a':
		var names []string
		for _, inner := range t.items {
			if inner.kind != ',' {
				names = append(names, moduleNames(inner)...)
			}
		}
		return names
	}
	return []string{name}
}

func moduleFromPath(v string) string {
	v = strings.TrimSpace(v)
	base := v
	if i := strings.LastIndexAny(base, `/\`); i >= 0 {
		base = base[i+1:]
	}
	lower := strings.ToLower(base)
	switch {
	case strings.HasSuffix(lower, ModuleExt) || strings.HasSuffix(lower, ManifestExt):
		base = base[:len(base)-len(ModuleExt)]
	case strings.HasSuffix(lower, ".dll") || strings.HasSuffix(lower, ".ps1") || strings.HasSuffix(lower, ".cdxml") || strings.HasSuffix(lower, ".xml"):
		return ""
	}
	if !moduleIdentRE.MatchString(base) {
		return ""
	}
	return base
}
