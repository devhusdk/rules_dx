package python

import (
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const entryPointAttr = "entry_point"

type script struct{ name, entryPoint, module, function string }

func parseEntryPoint(target string) (string, string, bool) {
	target, _, _ = strings.Cut(target, "[")
	module, function, found := strings.Cut(strings.TrimSpace(target), ":")
	return strings.TrimSpace(module), strings.TrimSpace(function), found && module != "" && function != ""
}

func moduleOnDisk(args language.GenerateArgs, module string) bool {
	file := strings.ReplaceAll(module, ".", "/")
	return slices.ContainsFunc([]string{"", "src"}, func(root string) bool {
		return common.IsFile(args.Config, path.Join(args.Rel, root, file+".py")) ||
			common.IsFile(args.Config, path.Join(args.Rel, root, file, "__init__.py"))
	})
}

func firstPartyScripts(args language.GenerateArgs, state *metadataState, sources []string) []script {
	var out []script
	for _, name := range slices.Sorted(maps.Keys(state.scripts)) {
		module, function, ok := parseEntryPoint(state.scripts[name])
		if !ok || !moduleOnDisk(args, module) {
			continue
		}
		if _, err := label.Parse(":" + name); err != nil {
			continue
		}
		target := name
		if slices.Contains(sources, name+".py") {
			target = name + "_script"
		}
		out = append(out, script{name: target, entryPoint: module + ":" + function, module: module, function: function})
	}
	return out
}

func (s script) rule() (*rule.Rule, []common.ImportRef, error) {
	function, _, _ := strings.Cut(s.function, ".")
	refs, err := importRefs(ParseModule([]byte("from "+s.module+" import "+function+"\n")).Imports, "")
	r := rule.NewRule(binaryKind, s.name)
	r.SetAttr(entryPointAttr, s.entryPoint)
	return r, refs, err
}

func droppedScript(args language.GenerateArgs, entryPoint string) bool {
	state := metadataAt(args.Config)
	if !state.bindsIn(args.Rel) {
		return false
	}
	return !slices.ContainsFunc(firstPartyScripts(args, state, nil), func(s script) bool { return s.entryPoint == entryPoint })
}
