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

var compiledExts = map[string]string{".ts": ".js", ".mts": ".mjs", ".cts": ".cjs"}

func inPackageBin(c *config.Config, file string) (bool, error) {
	owner := OwningPackageJSON(c, path.Dir(file))
	if owner == "" {
		return false, nil
	}
	pkg, err := readPackageJSON(c, owner)
	if err != nil {
		return false, err
	}
	names := []string{file}
	ext := path.Ext(file)
	if compiled := strings.TrimSuffix(file, ext) + compiledExts[ext]; compiledExts[ext] != "" {
		names = append(names, compiled)
	}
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

type JSPrograms struct {
	naming   JSNaming
	binaries map[string]string
}

func (n JSNaming) Programs(files []string, sources []JSSource) JSPrograms {
	p := JSPrograms{naming: n, binaries: make(map[string]string, len(files))}
	for _, file := range files {
		p.binaries[file] = ""
	}
	for _, source := range sources {
		if source.Entry {
			p.binaries[source.Src] = BinaryName(source.Name)
		}
	}
	return p
}

func (p JSPrograms) RunBy(r *rule.Rule, asWritten func(src string) bool) func(src string) bool {
	return func(src string) bool {
		binary, onDisk := p.binaries[src]
		if !onDisk && p.naming.CanRun(src) {
			if target, err := p.naming.TargetName(src); err == nil {
				binary = BinaryName(target)
			}
		}
		return r != nil && binary == r.Name() && (p.naming.IsEntry(src) || asWritten(src))
	}
}
