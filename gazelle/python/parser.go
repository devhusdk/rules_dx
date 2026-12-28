package python

import (
	"maps"
	"slices"
	"sort"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/python"
)

var grammar = sync.OnceValue(func() *ts.Language { return python.Language() })

type Import struct {
	Level    int
	Module   string
	Names    []string
	Optional bool
}

type Module struct {
	Imports   []Import
	Mentioned []Import
	RunsMain  bool
	RunsCode  bool
	OnlyTests bool
	TestCases bool
	Broken    bool

	DefinesTests bool

	DjangoSettings []string
}

func ParseModule(content []byte) Module {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	var module Module
	module.Imports, module.Mentioned = parseImports(tree)
	module.Broken = tree.HasError
	if tree.Root == nil {
		return module
	}
	module.DjangoSettings = djangoSettingsModules(tree)
	runsCode := false
	usesPytest := slices.ContainsFunc(module.Imports, func(imp Import) bool { return imp.Level == 0 && imp.Module == pytestImport })
	for _, n := range tree.Root.Children() {
		switch kind := tree.Type(n); {
		case !n.IsNamed(), kind == "comment", kind == "type_alias_statement", strings.HasPrefix(kind, "import_"), kind == "future_import_statement":
		case kind == "function_definition", kind == "class_definition", kind == "decorated_definition":
			tests := definesTestFunc(tree, n)
			module.DefinesTests = module.DefinesTests || tests
			module.TestCases = module.TestCases || tests && (usesPytest || isSubclass(tree, n))
		case kind == "if_statement" && isTypeChecking(tree, n):
		default:
			module.RunsMain = module.RunsMain || kind == "if_statement" && namesMain(tree, n) || callsMain(tree, n)
			runsCode = runsCode || kind != "expression_statement" || !isBinding(tree, n)
		}
	}
	module.RunsCode = runsCode || module.RunsMain
	module.OnlyTests = module.DefinesTests && !module.RunsCode
	return module
}

func isSubclass(tree *treesitter.Tree, n *ts.Node) bool {
	if tree.Type(n) == "decorated_definition" {
		n = n.ChildByFieldName("definition", grammar())
	}
	return n.ChildByFieldName("superclasses", grammar()) != nil
}

func definesTestFunc(tree *treesitter.Tree, n *ts.Node) bool {
	found := false
	tree.Walk(n, func(c *ts.Node) bool {
		if tree.Type(c) != "function_definition" {
			return !found
		}
		name := c.ChildByFieldName("name", grammar())
		found = found || name != nil && strings.HasPrefix(tree.Text(name), "test")
		return false
	})
	return found
}

func namesMain(tree *treesitter.Tree, n *ts.Node) bool {
	found := false
	tree.Walk(n.ChildByFieldName("condition", grammar()), func(c *ts.Node) bool {
		found = found || tree.Type(c) == "identifier" && tree.Text(c) == "__name__"
		return !found
	})
	return found
}

func isBinding(tree *treesitter.Tree, n *ts.Node) bool {
	return !slices.ContainsFunc(n.Children(), func(c *ts.Node) bool {
		kind := tree.Type(c)
		return c.IsNamed() && kind != "string" && kind != "concatenated_string" && kind != "assignment" && kind != "comment"
	})
}

func callsMain(tree *treesitter.Tree, n *ts.Node) bool {
	found := false
	tree.Walk(n, func(c *ts.Node) bool {
		if kind := tree.Type(c); found || kind == "function_definition" || kind == "class_definition" || kind == "lambda" {
			return false
		}
		if tree.Type(c) == "call" {
			if fn := c.ChildByFieldName("function", grammar()); fn != nil {
				name := tree.Dotted(fn)
				found = name == "main" || strings.HasSuffix(name, ".main")
			}
		}
		return !found
	})
	return found
}

func parseImports(tree *treesitter.Tree) (needed, mentioned []Import) {
	imports, mentions := make(map[string]Import), make(map[string]Import)
	set := imports
	optional := false
	addImport := func(imp Import) {
		imp.Module = strings.TrimSpace(imp.Module)
		if imp.Module == "" && imp.Level == 0 {
			return
		}
		sort.Strings(imp.Names)
		imp.Names = slices.Compact(imp.Names)
		key := strings.Repeat(".", imp.Level) + imp.Module + " " + strings.Join(imp.Names, ",")
		imp.Optional = optional
		if prev, ok := set[key]; ok {
			imp.Optional = imp.Optional && prev.Optional
		}
		set[key] = imp
	}
	add := func(module string) { addImport(Import{Module: module}) }
	if tree.Root != nil {
		var visit func(n *ts.Node) bool
		visitMentions := func(mention func()) {
			outer := set
			set = mentions
			mention()
			set = outer
		}
		visitGuarded := func(guard *ts.Node) {
			for _, c := range guard.Children() {
				if tree.Type(c) != "block" {
					tree.Walk(c, visit)
					continue
				}
				outer := optional
				optional = true
				tree.Walk(c, visit)
				optional = outer
			}
		}
		visit = func(n *ts.Node) bool {
			switch tree.Type(n) {
			case "import_statement":
				for _, c := range n.Children() {
					switch tree.Type(c) {
					case "dotted_name":
						add(tree.Dotted(c))
					case "aliased_import":
						if name := c.ChildByFieldName("name", grammar()); name != nil {
							add(tree.Dotted(name))
						}
					}
				}
				return false
			case "import_from_statement":
				if imp, ok := fromImport(tree, n); ok {
					addImport(imp)
				}
				return false
			case "if_statement":
				if isTypeChecking(tree, n) {
					for _, c := range n.Children() {
						switch tree.Type(c) {
						case "block":
							visitMentions(func() { tree.Walk(c, visit) })
						case "elif_clause", "else_clause":
							tree.Walk(c, visit)
						}
					}
					return false
				}
			case "try_statement":
				if catchesImportError(tree, n) {
					visitGuarded(n)
					return false
				}
			case "with_statement":
				if suppressesImportError(tree, n) {
					visitGuarded(n)
					return false
				}
			case "call":
				if name, pkg, ok := dynamicImport(tree, n); ok && strings.HasPrefix(name, ".") {
					visitMentions(func() { addImport(relativeImport(tree, name, pkg)) })
				} else if ok {
					add(name)
				}
			}
			return true
		}
		tree.Walk(tree.Root, visit)
		addPytestPlugins(tree, add)
	}
	return sortedImports(imports), sortedImports(mentions)
}

func sortedImports(set map[string]Import) []Import {
	var out []Import
	for _, key := range slices.Sorted(maps.Keys(set)) {
		out = append(out, set[key])
	}
	return out
}

func fromImport(tree *treesitter.Tree, n *ts.Node) (Import, bool) {
	mod := n.ChildByFieldName("module_name", grammar())
	if mod == nil {
		return Import{}, false
	}
	var imp Import
	switch tree.Type(mod) {
	case "dotted_name":
		imp.Module = tree.Dotted(mod)
	case "relative_import":
		text := tree.Dotted(mod)
		module := strings.TrimLeft(text, ".")
		imp.Level = len(text) - len(module)
		imp.Module = module
	default:
		return Import{}, false
	}
	afterImport := false
	for _, c := range n.Children() {
		switch tree.Type(c) {
		case "import":
			afterImport = true
		case "dotted_name":
			if afterImport {
				imp.Names = append(imp.Names, tree.Dotted(c))
			}
		case "aliased_import":
			if name := c.ChildByFieldName("name", grammar()); name != nil && afterImport {
				imp.Names = append(imp.Names, tree.Dotted(name))
			}
		}
	}
	return imp, true
}

func dynamicImport(tree *treesitter.Tree, call *ts.Node) (name string, pkg *ts.Node, ok bool) {
	fn := call.ChildByFieldName("function", grammar())
	if fn == nil {
		return "", nil, false
	}
	switch tree.Type(fn) {
	case "identifier":
		if tree.Text(fn) != "import_module" {
			return "", nil, false
		}
	case "attribute":
		attr := fn.ChildByFieldName("attribute", grammar())
		if attr == nil || tree.Text(attr) != "import_module" {
			return "", nil, false
		}
	default:
		return "", nil, false
	}
	args := call.ChildByFieldName("arguments", grammar())
	if args == nil {
		return "", nil, false
	}
	var positional []*ts.Node
	for _, a := range args.Children() {
		switch {
		case !a.IsNamed() || tree.Type(a) == "comment":
		case tree.Type(a) != "keyword_argument":
			positional = append(positional, a)
		case tree.Text(a.ChildByFieldName("name", grammar())) == "package":
			pkg = a.ChildByFieldName("value", grammar())
		}
	}
	if len(positional) == 0 {
		return "", nil, false
	}
	if len(positional) > 1 {
		pkg = positional[1]
	}
	name, ok = pythonString(tree, positional[0])
	return name, pkg, ok
}

func relativeImport(tree *treesitter.Tree, name string, pkg *ts.Node) Import {
	module := strings.TrimLeft(name, ".")
	level := len(name) - len(module)
	base, literal := pythonString(tree, pkg)
	if !literal {
		return Import{Level: level, Module: module}
	}
	parts := strings.Split(base, ".")
	parts = parts[:max(0, len(parts)-level+1)]
	if module != "" {
		parts = append(parts, module)
	}
	return Import{Module: strings.Join(parts, ".")}
}

var pytestBuiltinPlugins = map[string]bool{
	"mark": true, "main": true, "runner": true, "fixtures": true, "helpconfig": true,
	"python": true, "terminal": true, "debugging": true, "unittest": true, "capture": true,
	"skipping": true, "legacypath": true, "tmpdir": true, "monkeypatch": true, "recwarn": true,
	"pastebin": true, "assertion": true, "junitxml": true, "doctest": true, "cacheprovider": true,
	"setuponly": true, "setupplan": true, "stepwise": true, "unraisableexception": true,
	"threadexception": true, "warnings": true, "logging": true, "reports": true,
	"faulthandler": true, "subtests": true, "pytester": true, "pytester_assertions": true,
	"terminalprogress": true, "nose": true, "freeze_support": true,
}

func addPytestPlugins(tree *treesitter.Tree, add func(string)) {
	addName := func(name string) {
		name = strings.TrimSpace(name)
		if name == "" || strings.HasPrefix(name, ".") || pytestBuiltinPlugins[name] {
			return
		}
		add(name)
	}
	tree.Walk(tree.Root, func(n *ts.Node) bool {
		switch tree.Type(n) {
		case "function_definition", "class_definition", "lambda":
			return false
		case "assignment":
		default:
			return true
		}
		left := n.ChildByFieldName("left", grammar())
		if left == nil || tree.Type(left) != "identifier" || tree.Text(left) != "pytest_plugins" {
			return true
		}
		right := n.ChildByFieldName("right", grammar())
		for right != nil && tree.Type(right) == "assignment" {
			right = right.ChildByFieldName("right", grammar())
		}
		right = unparen(tree, right)
		if right == nil || right.HasError() {
			return true
		}
		switch tree.Type(right) {
		case "list", "tuple", "expression_list":
			for _, c := range right.Children() {
				if !c.IsNamed() {
					continue
				}
				if v, ok := pythonString(tree, c); ok {
					addName(v)
				}
			}
		default:
			if v, ok := pythonString(tree, right); ok {
				for name := range strings.SplitSeq(v, ",") {
					addName(name)
				}
			}
		}
		return true
	})
}

func unparen(tree *treesitter.Tree, n *ts.Node) *ts.Node {
	for n != nil && tree.Type(n) == "parenthesized_expression" {
		var inner *ts.Node
		for _, c := range n.Children() {
			if c.IsNamed() && tree.Type(c) != "comment" {
				inner = c
				break
			}
		}
		n = inner
	}
	return n
}

func pythonString(tree *treesitter.Tree, n *ts.Node) (string, bool) {
	n = unparen(tree, n)
	if n == nil || n.HasError() {
		return "", false
	}
	switch tree.Type(n) {
	case "concatenated_string":
		var b strings.Builder
		for _, c := range n.Children() {
			if !c.IsNamed() || tree.Type(c) == "comment" {
				continue
			}
			part, ok := pythonString(tree, c)
			if !ok {
				return "", false
			}
			b.WriteString(part)
		}
		return b.String(), true
	case "string":
	default:
		return "", false
	}
	s := tree.Text(n)
	quote := strings.IndexAny(s, `"'`)
	if quote < 0 {
		return "", false
	}
	prefix := strings.ToLower(s[:quote])
	if prefix != "" && prefix != "r" && prefix != "u" {
		return "", false
	}
	s = s[quote:]
	switch {
	case len(s) >= 6 && (strings.HasPrefix(s, `"""`) || strings.HasPrefix(s, `'''`)) && strings.HasSuffix(s, s[:3]):
		s = s[3 : len(s)-3]
	case len(s) >= 2 && s[len(s)-1] == s[0]:
		s = s[1 : len(s)-1]
	default:
		return "", false
	}
	if prefix != "r" && strings.Contains(s, `\`) {
		return "", false
	}
	return s, true
}

var importErrorBases = map[string]bool{"ImportError": true, "ModuleNotFoundError": true, "Exception": true, "BaseException": true}

func catchesImportError(tree *treesitter.Tree, try *ts.Node) bool {
	for _, clause := range try.Children() {
		if tree.Type(clause) != "except_clause" {
			continue
		}
		bare, caught := true, false
		for _, c := range clause.Children() {
			if tree.Type(c) == "block" {
				break
			}
			if !c.IsNamed() || tree.Type(c) == "comment" {
				continue
			}
			bare = false
			caught = caught || namesImportError(tree, c)
		}
		if bare || caught {
			return true
		}
	}
	return false
}

func suppressesImportError(tree *treesitter.Tree, with *ts.Node) bool {
	clause := tree.FirstChild(with, "with_clause")
	found := false
	tree.Walk(clause, func(n *ts.Node) bool {
		if tree.Type(n) == "call" {
			if fn := n.ChildByFieldName("function", grammar()); fn != nil {
				name := tree.Dotted(fn)
				found = found || (name == "suppress" || name == "contextlib.suppress") &&
					namesImportError(tree, n.ChildByFieldName("arguments", grammar()))
			}
			return false
		}
		return !found
	})
	return found
}

func namesImportError(tree *treesitter.Tree, n *ts.Node) bool {
	found := false
	tree.Walk(n, func(c *ts.Node) bool {
		found = found || tree.Type(c) == "identifier" && importErrorBases[tree.Text(c)]
		return !found
	})
	return found
}

func isTypeChecking(tree *treesitter.Tree, n *ts.Node) bool {
	cond := n.ChildByFieldName("condition", grammar())
	if cond == nil {
		return false
	}
	switch tree.Type(cond) {
	case "identifier":
		return tree.Text(cond) == "TYPE_CHECKING"
	case "attribute":
		attr := cond.ChildByFieldName("attribute", grammar())
		return attr != nil && tree.Text(attr) == "TYPE_CHECKING"
	}
	return false
}
