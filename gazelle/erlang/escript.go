package erlang

import (
	"fmt"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const escriptSuffix = "_escript"

type escript struct {
	app, name, emuArgs string
}

func readEscript(args language.GenerateArgs, app string) (*escript, error) {
	for _, dir := range configDirs(args.Rel) {
		file := filepath.Join(args.Config.RepoRoot, filepath.FromSlash(dir), RebarConfig)
		content, err := common.ReadOptional(file)
		if err != nil {
			return nil, err
		}
		found := parseEscript(content)
		if found == nil {
			continue
		}
		if found.app == "" && dir == args.Rel {
			found.app = app
		}
		if found.app != app {
			return nil, nil
		}
		if found.name == "" {
			found.name = app
		}
		return found, nil
	}
	return nil, nil
}

func parseEscript(content []byte) *escript {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	if tree.HasError {
		return nil
	}
	var found escript
	for _, term := range tree.Root.Children() {
		if tree.Type(term) != "tuple" {
			continue
		}
		switch firstAtom(tree, term) {
		case "escript_main_app":
			found.app = secondAtom(tree, term)
		case "escript_name":
			found.name = secondAtom(tree, term)
		case "escript_emu_args":
			found.emuArgs = emulatorArgs(tree, term)
		}
	}
	if found.app == "" && found.name == "" {
		return nil
	}
	return &found
}

func secondAtom(tree *treesitter.Tree, tuple *treesitter.Node) string {
	var atoms []string
	for _, child := range tuple.Children() {
		if tree.Type(child) == "atom" {
			atoms = append(atoms, atomText(tree.Text(child)))
		}
	}
	if len(atoms) < 2 {
		return ""
	}
	return atoms[1]
}

func emulatorArgs(tree *treesitter.Tree, tuple *treesitter.Node) string {
	var text strings.Builder
	tree.Walk(tuple, func(n *treesitter.Node) bool {
		if tree.Type(n) != "string" {
			return true
		}
		text.WriteString(strings.TrimSuffix(strings.TrimPrefix(tree.Text(n), `"`), `"`))
		return false
	})
	return strings.TrimSpace(strings.TrimSuffix(strings.TrimPrefix(strings.TrimSpace(text.String()), "%%!"), `\n`))
}

func (e *escript) rule(args language.GenerateArgs, apps []string, native bool) *rule.Rule {
	if e == nil || len(apps) != 1 || native {
		return nil
	}
	app := apps[0]
	if written := common.ExistingRule(args.File, AppKind, app); written != nil && written.Attr("nifs") != nil {
		return nil
	}
	name := e.name
	if name == app || args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool { return r.Name() == name && r.Kind() != EscriptKind }) {
		name += escriptSuffix
	}
	written := writtenEscripts(args)
	bundles := func(r *rule.Rule) bool {
		bundled, _ := common.SiblingName(args.Config, args.Rel, r.AttrString("app"))
		return bundled == app
	}
	if slices.ContainsFunc(written, bundles) && !slices.ContainsFunc(written, func(r *rule.Rule) bool { return r.Name() == name && bundles(r) }) {
		return nil
	}
	r := rule.NewRule(EscriptKind, name)
	r.SetAttr("app", ":"+app)
	if existing := common.ExistingRule(args.File, EscriptKind, name); e.emuArgs == "" && existing != nil && existing.Attr("headers") != nil {
		r.SetAttr("headers", existing.Attr("headers"))
	} else if name != e.app || e.emuArgs != "" {
		r.SetAttr("headers", []string{"shebang", fmt.Sprintf(`{emu_args, "%s"}`, e.launch())})
	}
	common.MarkFixtureTestonly(args, r)
	return r
}

func (e *escript) launch() string {
	switch {
	case e.emuArgs == "":
		return "-escript main " + e.app
	case slices.Contains(strings.Fields(e.emuArgs), "-escript"):
		return e.emuArgs
	}
	return e.emuArgs + " -escript main " + e.name
}

func writtenEscripts(args language.GenerateArgs) []*rule.Rule {
	var written []*rule.Rule
	for _, name := range ruleNames(args.File, EscriptKind) {
		existing := common.ExistingRule(args.File, EscriptKind, name)
		again := rule.NewRule(EscriptKind, name)
		for _, attr := range []string{"app", "headers"} {
			if value := existing.Attr(attr); value != nil {
				again.SetAttr(attr, value)
			}
		}
		written = append(written, again)
	}
	return written
}
