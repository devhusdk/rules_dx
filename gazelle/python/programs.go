package python

import (
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const packageEntry = "main.py"

type program struct{ src, binary, library string }

type writtenPrograms map[string]program

func isProgram(src string, module Module) bool {
	if !mayBeProgram(src) {
		return false
	}
	base := path.Base(src)
	return base == packageEntry || (base == "__main__.py" || module.RunsMain) && !slices.ContainsFunc(module.Imports, func(imp Import) bool {
		return imp.Level > 0 && !imp.Optional
	})
}

func mayBeProgram(src string) bool {
	return strings.HasSuffix(src, ".py") && !IsTestFile(src) && !IsConftest(src) && path.Base(src) != "__init__.py"
}

func (w writtenPrograms) claim(library string, srcs []string, inPackage func(src string) bool) ([]program, error) {
	var programs []program
	for _, src := range srcs {
		target := library
		if src != packageEntry && inPackage(src) {
			name, err := TargetName(src)
			if err != nil {
				return nil, err
			}
			target = name
		}
		p := program{src: src, binary: common.BinaryName(target), library: library}
		if src == packageEntry {
			programs = slices.Insert(programs, 0, p)
		} else {
			programs = append(programs, p)
		}
	}
	for _, p := range programs {
		if !w.claimed(p.binary) {
			w[p.src] = p
		}
	}
	return programs, nil
}

func (w writtenPrograms) claimed(binary string) bool {
	for _, p := range w {
		if p.binary == binary {
			return true
		}
	}
	return false
}

func (w writtenPrograms) by(r *rule.Rule) func(src string) bool {
	return func(src string) bool {
		p, onDisk := w[src]
		if !onDisk {
			return mayBeProgram(src)
		}
		return p.binary == r.Name() && slices.Equal(r.AttrStrings("deps"), []string{":" + p.library})
	}
}

func generatedBinary(r *rule.Rule) bool {
	if common.GeneratedBinary(r, "deps") {
		return true
	}
	name, err := TargetName(r.AttrString("main"))
	deps := r.AttrStrings("deps")
	return err == nil && r.Name() == common.BinaryName(name) && len(deps) == 1 && strings.HasPrefix(deps[0], ":")
}
