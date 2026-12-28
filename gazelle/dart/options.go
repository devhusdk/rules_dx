package dart

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"go.yaml.in/yaml/v3"
)

const (
	configKind  = "dart_config"
	configName  = "analysis_options"
	optionsFile = "analysis_options.yaml"
)

func configKindInfo() rule.KindInfo {
	info := holderKind("src", "deps")
	info.ResolveAttrs = map[string]bool{"deps": true}
	return info
}

type includes []string

func (i *includes) UnmarshalYAML(node *yaml.Node) error {
	if node.Kind == yaml.ScalarNode {
		*i = includes{node.Value}
		return nil
	}
	return node.Decode((*[]string)(i))
}

func includedPackages(content []byte) ([]common.ImportRef, error) {
	var options struct {
		Include includes `yaml:"include"`
	}
	if err := yaml.Unmarshal(content, &options); err != nil {
		return nil, err
	}
	var refs []common.ImportRef
	for _, uri := range options.Include {
		if rest, ok := strings.CutPrefix(uri, packageScheme); ok {
			name, _, _ := strings.Cut(rest, "/")
			refs = append(refs, common.ImportRef{Spec: uri, Root: name})
		}
	}
	return refs, nil
}

func writtenConfig(file *rule.File) *rule.Rule {
	if file == nil {
		return nil
	}
	for _, r := range file.Rules {
		if r.Kind() == configKind && slices.ContainsFunc(common.LocalSources(file, r, "src"), func(src string) bool { return path.Clean(src) == optionsFile }) {
			return r
		}
	}
	return nil
}

func declaredPackages(args language.GenerateArgs) (func(name string) bool, error) {
	if !slices.Contains(args.RegularFiles, pubManifestFile) {
		return func(string) bool { return true }, nil
	}
	content, err := common.ReadSource(filepath.Join(args.Dir, pubManifestFile))
	if err != nil {
		return nil, err
	}
	spec, err := ParsePubspec(content)
	if err != nil {
		return nil, err
	}
	return func(name string) bool { return name == spec.Name || spec.Deps[name] || spec.DevDeps[name] }, nil
}

func addRootConfig(args language.GenerateArgs, result language.GenerateResult, rep common.Reporter) language.GenerateResult {
	if args.Rel != "" || rep.Failed() {
		return result
	}
	written := writtenConfig(args.File)
	if !slices.Contains(args.RegularFiles, optionsFile) {
		if written != nil && !common.IsFile(args.Config, optionsFile) && !common.RuleOutputs(args.File.Rules...)[optionsFile] {
			result.Empty = append(result.Empty, rule.NewRule(configKind, written.Name()))
		}
		return result
	}
	content, err := common.ReadSource(filepath.Join(args.Dir, optionsFile))
	if err != nil {
		common.FailRead(rep.Fail, languageName, args.Rel, optionsFile, err)
		return result
	}
	refs, err := includedPackages(content)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "dart: %s: %v", optionsFile, err)
		return result
	}
	if len(refs) == 0 && written == nil {
		return result
	}
	declares, err := declaredPackages(args)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "dart: %s: %v", pubManifestFile, err)
		return result
	}
	for _, ref := range refs {
		if !declares(ref.Root) {
			rep.Fail(common.InPackage(args.Rel), "dart: %s includes package:%s, which %s does not declare; add it to dev_dependencies", optionsFile, ref.Root, pubManifestFile)
		}
	}
	name := configName
	if written != nil {
		name = written.Name()
	}
	r := rule.NewRule(configKind, name)
	r.SetAttr("src", optionsFile)
	if common.ShouldSetVisibility(args) {
		r.SetAttr("visibility", []string{"//visibility:public"})
	}
	result.Gen = append(result.Gen, r)
	result.Imports = append(result.Imports, wrapRefs(refs))
	return result
}
