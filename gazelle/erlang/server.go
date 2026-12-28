package erlang

import (
	"path"
	"path/filepath"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const configExt = ".config"

func shellConfig(args language.GenerateArgs) (string, error) {
	content, err := common.ReadOptional(filepath.Join(args.Dir, RebarConfig))
	if err != nil {
		return "", err
	}
	file := path.Clean(parseShellConfig(content))
	if path.Ext(file) != configExt || !common.OwnsFile(args, file) {
		return "", nil
	}
	return file, nil
}

func parseShellConfig(content []byte) string {
	tree := treesitter.Parse(grammar(), content)
	defer tree.Release()
	if tree.HasError {
		return ""
	}
	for _, term := range tree.Root.Children() {
		if tree.Type(term) != "tuple" || firstAtom(tree, term) != "shell" {
			continue
		}
		options := tree.FirstChild(term, "list")
		if options == nil {
			continue
		}
		for _, option := range options.Children() {
			if tree.Type(option) != "tuple" || firstAtom(tree, option) != "config" {
				continue
			}
			if file := tree.FirstChild(option, "string"); file != nil {
				return strings.Trim(tree.Text(file), `"`)
			}
		}
	}
	return ""
}

func generatedServer(args language.GenerateArgs, apps []string, taken ...string) (*rule.Rule, error) {
	name, app := common.ServerOf(args, BinaryKind, apps, taken...)
	if name == "" {
		return nil, nil
	}
	config, err := shellConfig(args)
	if err != nil {
		return nil, err
	}
	r := serverRule(name, app, config)
	if old := common.ExistingRule(args.File, BinaryKind, name); old != nil && old.Attr("sys_config") != nil {
		written := old.AttrString("sys_config")
		if !common.IsLocalPath(written) || common.OwnsFile(args, written) {
			r.SetAttr("sys_config", old.Attr("sys_config"))
		}
	}
	common.MarkFixtureTestonly(args, r)
	return r, nil
}

func serverRule(name, app, config string) *rule.Rule {
	r := rule.NewRule(BinaryKind, name)
	r.SetAttr("app", ":"+app)
	if config != "" {
		r.SetAttr("sys_config", config)
	}
	return r
}

func writtenServers(args language.GenerateArgs) []*rule.Rule {
	return common.WrittenServers(args.File, BinaryKind, func(name, app string, r *rule.Rule) *rule.Rule {
		return serverRule(name, app, r.AttrString("sys_config"))
	})
}
