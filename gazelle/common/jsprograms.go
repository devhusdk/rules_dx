package common

import (
	"encoding/json"
	"errors"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type packageBins []string

func (b *packageBins) UnmarshalJSON(data []byte) error {
	var one string
	if json.Unmarshal(data, &one) == nil {
		*b = packageBins{one}
		return nil
	}
	var named map[string]string
	if json.Unmarshal(data, &named) != nil {
		return errors.New(`"bin" is neither a path nor an object that maps command names to paths`)
	}
	*b = nil
	for _, file := range named {
		*b = append(*b, file)
	}
	return nil
}

func inPackageBin(c *config.Config, file string) (bool, error) {
	owner := OwningPackageJSON(c, path.Dir(file))
	if owner == "" {
		return false, nil
	}
	pkg, err := readPackageJSON(c, owner)
	if err != nil {
		return false, err
	}
	names := append(compiledNames(file), file)
	return slices.ContainsFunc(pkg.Bin, func(bin string) bool {
		return bin != "" && slices.Contains(names, path.Join(path.Dir(owner), bin))
	}), nil
}

func (n JSNaming) isProgram(args language.GenerateArgs, src string, content []byte) (bool, error) {
	if !n.CanRun(src) {
		return false, nil
	}
	if interpreter := Shebang(content); n.IsEntry(src) || interpreter == "node" || interpreter == "nodejs" {
		return true, nil
	}
	return inPackageBin(args.Config, path.Join(args.Rel, src))
}

func compiledHere(args language.GenerateArgs, name string) bool {
	stem := strings.TrimSuffix(name, path.Ext(name))
	return slices.ContainsFunc(JSModuleExts, func(ext string) bool {
		return slices.Contains(compiledNames(stem+ext), name) && sourceOnDisk(args.Dir, stem+ext)
	})
}

func JSBinaryHolder(args language.GenerateArgs, kind, binary, src string, manages func(*rule.Rule) bool) (holder *rule.Rule, covered bool) {
	existing := ExistingRule(args.File, kind, binary)
	if existing == nil || manages(existing) {
		return nil, false
	}
	srcs := BinaryMain(args.File, existing)
	if len(srcs) == 0 || slices.Contains(srcs, src) {
		return nil, true
	}
	return hold(existing), false
}

func RunsMain(file *rule.File, r *rule.Rule, src string) bool {
	main, local := LocalSource(file.Pkg, r.AttrString("main"))
	return r.Attr("main") == nil || local && main == src
}

func IsLibraryLabel(file *rule.File, libraryKind string, source JSSource, value string) bool {
	library, local := LocalSource(file.Pkg, value)
	if !local || library == source.Name {
		return local
	}
	return ExistingRule(file, libraryKind, source.Name) == nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		return r.Kind() == libraryKind && library == r.Name() && slices.Contains(r.AttrStrings("srcs"), source.Src)
	})
}
