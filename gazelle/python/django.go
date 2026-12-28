package python

import (
	"fmt"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"
	ts "github.com/odvcencio/gotreesitter"
)

const (
	djangoSettingsVariable = "DJANGO_SETTINGS_MODULE"
	djangoAppsSetting      = "INSTALLED_APPS"
)

var (
	djangoModuleSettings = []string{djangoAppsSetting, "MIDDLEWARE", "ROOT_URLCONF", "WSGI_APPLICATION", "ASGI_APPLICATION"}
	djangoAppModules     = []string{"migrations", "templatetags", "management.commands"}
	dottedName           = regexp.MustCompile(`^[A-Za-z_]\w*(\.[A-Za-z_]\w*)*$`)
)

type settingValue struct {
	module, setting string
	optional        bool
}

type settingsModule struct {
	bindings map[string][]settingValue
	bases    []Import
}

func djangoSettingsModules(tree *treesitter.Tree) []string {
	var modules []string
	add := func(key, value *ts.Node) {
		if name, ok := pythonString(tree, key); !ok || name != djangoSettingsVariable {
			return
		}
		if module, ok := pythonString(tree, value); ok && dottedName.MatchString(module) {
			modules = append(modules, module)
		}
	}
	tree.Walk(tree.Root, func(n *ts.Node) bool {
		switch tree.Type(n) {
		case "call":
			args := n.ChildByFieldName("arguments", grammar())
			if fn := n.ChildByFieldName("function", grammar()); fn == nil || args == nil || !strings.HasSuffix(tree.Dotted(fn), "environ.setdefault") {
				return true
			}
			if values := namedChildren(tree, args); len(values) == 2 {
				add(values[0], values[1])
			}
		case "assignment":
			left := n.ChildByFieldName("left", grammar())
			if left != nil && tree.Type(left) == "subscript" {
				add(left.ChildByFieldName("subscript", grammar()), n.ChildByFieldName("right", grammar()))
			}
		}
		return true
	})
	return modules
}

func namedChildren(tree *treesitter.Tree, n *ts.Node) []*ts.Node {
	return slices.DeleteFunc(slices.Clone(n.Children()), func(c *ts.Node) bool { return !c.IsNamed() || tree.Type(c) == "comment" })
}

func parseSettings(content []byte) settingsModule {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	out := settingsModule{bindings: make(map[string][]settingValue)}
	if tree.Root == nil {
		return out
	}
	bind := func(target, value *ts.Node, optional bool) {
		if target != nil && tree.Type(target) == "identifier" {
			name := tree.Text(target)
			out.bindings[name] = append(out.bindings[name], settingValues(tree, value, optional)...)
		}
	}
	var visit func(n *ts.Node, optional bool)
	visit = func(n *ts.Node, optional bool) {
		switch tree.Type(n) {
		case "function_definition", "class_definition", "lambda":
			return
		case "if_statement", "try_statement", "for_statement", "while_statement", "match_statement":
			optional = true
		case "import_from_statement":
			if imp, ok := fromImport(tree, n); ok && (tree.FirstChild(n, "wildcard_import") != nil || slices.ContainsFunc(imp.Names, isModuleSetting)) {
				out.bases = append(out.bases, imp)
			}
			return
		case "assignment", "augmented_assignment":
			bind(n.ChildByFieldName("left", grammar()), n.ChildByFieldName("right", grammar()), optional)
		case "call":
			fn := n.ChildByFieldName("function", grammar())
			if fn == nil || tree.Type(fn) != "attribute" {
				return
			}
			switch tree.Text(fn.ChildByFieldName("attribute", grammar())) {
			case "append", "extend", "insert":
				for _, value := range namedChildren(tree, n.ChildByFieldName("arguments", grammar())) {
					bind(fn.ChildByFieldName("object", grammar()), value, optional)
				}
			}
			return
		}
		for _, c := range n.Children() {
			visit(c, optional)
		}
	}
	visit(tree.Root, false)
	return out
}

func isModuleSetting(name string) bool { return slices.Contains(djangoModuleSettings, name) }

func settingValues(tree *treesitter.Tree, n *ts.Node, optional bool) []settingValue {
	if n == nil {
		return nil
	}
	switch tree.Type(n) {
	case "string", "concatenated_string":
		if module, ok := pythonString(tree, n); ok && dottedName.MatchString(module) {
			return []settingValue{{module: module, optional: optional}}
		}
		return nil
	case "identifier":
		return []settingValue{{setting: tree.Text(n), optional: optional}}
	case "conditional_expression":
		optional = true
	case "list", "tuple", "set", "expression_list", "parenthesized_expression", "binary_operator", "list_splat":
	default:
		return nil
	}
	var values []settingValue
	for _, c := range n.Children() {
		values = append(values, settingValues(tree, c, optional)...)
	}
	return values
}

func (s settingsModule) modules(setting string, optional bool, seen map[string]bool) []Import {
	if seen[setting] {
		return nil
	}
	seen[setting] = true
	var modules []Import
	for _, value := range s.bindings[setting] {
		if value.module != "" {
			modules = append(modules, Import{Module: value.module, Optional: optional || value.optional})
		} else {
			modules = append(modules, s.modules(value.setting, optional || value.optional, seen)...)
		}
	}
	return modules
}

func readSettings(c *config.Config, rel, module string, into settingsModule, seen map[string]bool) error {
	if seen[module] {
		return nil
	}
	seen[module] = true
	file, ok := moduleFile(c, rel, module)
	if !ok {
		return nil
	}
	content, err := common.ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(file)))
	if err != nil {
		return fmt.Errorf("read %s: %w", file, err)
	}
	pkg := module
	if path.Base(file) != "__init__.py" {
		pkg = module[:max(strings.LastIndexByte(module, '.'), 0)]
	}
	parsed := parseSettings(content)
	for name, values := range parsed.bindings {
		into.bindings[name] = append(into.bindings[name], values...)
	}
	for _, base := range parsed.bases {
		base.Names = nil
		refs, refsErr := importRefs([]Import{base}, pkg)
		if refsErr != nil {
			return fmt.Errorf("%s: %w", file, refsErr)
		}
		for _, ref := range refs {
			if baseErr := readSettings(c, rel, ref.Spec, into, seen); baseErr != nil {
				return baseErr
			}
		}
	}
	return nil
}

func moduleFile(c *config.Config, rel, module string) (string, bool) {
	name := strings.ReplaceAll(module, ".", "/")
	for dir := range common.Ancestors(rel) {
		for _, file := range []string{path.Join(dir, name, "__init__.py"), path.Join(dir, name+".py")} {
			if common.IsFile(c, file) {
				return file, true
			}
		}
	}
	return "", false
}

func djangoRefs(c *config.Config, rel string, settings []string) ([]common.ImportRef, error) {
	var imports []Import
	for _, module := range settings {
		imports = append(imports, Import{Module: module, Optional: true})
		merged := settingsModule{bindings: make(map[string][]settingValue)}
		if err := readSettings(c, rel, module, merged, make(map[string]bool)); err != nil {
			return nil, err
		}
		for _, setting := range djangoModuleSettings {
			named := merged.modules(setting, false, make(map[string]bool))
			imports = append(imports, named...)
			if setting != djangoAppsSetting {
				continue
			}
			for _, app := range named {
				for pkg := app.Module; pkg != ""; pkg = pkg[:max(strings.LastIndexByte(pkg, '.'), 0)] {
					for _, below := range djangoAppModules {
						imports = append(imports, Import{Module: pkg + "." + below, Optional: true})
					}
				}
			}
		}
	}
	return importRefs(imports, "")
}
