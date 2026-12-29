package swift

import (
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

var swiftSystems = map[string]string{
	"Android":  "android",
	"FreeBSD":  "freebsd",
	"Linux":    "linux",
	"OpenBSD":  "openbsd",
	"WASI":     "wasi",
	"Windows":  "windows",
	"iOS":      "ios",
	"macOS":    "macos",
	"tvOS":     "tvos",
	"visionOS": "visionos",
	"watchOS":  "watchos",
}

type platforms struct {
	only   []string
	except []string
}

func (p platforms) any() bool { return len(p.only) == 0 && len(p.except) == 0 }

func (p platforms) or(other platforms) platforms {
	without := func(names, removed []string) []string {
		return slices.DeleteFunc(slices.Clone(names), func(name string) bool { return slices.Contains(removed, name) })
	}
	switch {
	case p.any() || other.any():
		return platforms{}
	case len(p.only) > 0 && len(other.only) > 0:
		both := slices.Concat(p.only, other.only)
		slices.Sort(both)
		return platforms{only: slices.Compact(both)}
	case len(p.only) > 0:
		return platforms{except: without(other.except, p.only)}
	case len(other.only) > 0:
		return platforms{except: without(p.except, other.only)}
	}
	return platforms{except: without(p.except, without(p.except, other.except))}
}

func (p platforms) value() rule.SelectStringListValue {
	names, listed, otherwise := p.only, []string{}, []string{common.IncompatiblePlatform}
	if len(p.except) > 0 {
		names, listed, otherwise = p.except, otherwise, listed
	}
	value := rule.SelectStringListValue{common.AnyPlatform: otherwise}
	for _, name := range names {
		value[common.OSConstraint+name] = listed
	}
	return value
}

func conditionAt(tokens []manifestToken) platforms {
	var found platforms
	joiner := ""
	for i := 0; ; {
		negated := i < len(tokens) && tokens[i].is("!")
		if negated {
			i++
		}
		if i+3 >= len(tokens) || !tokens[i].is("os") || !tokens[i+1].is("(") || !tokens[i+3].is(")") {
			return platforms{}
		}
		name, known := swiftSystems[tokens[i+2].text]
		if !known {
			return platforms{}
		}
		if negated {
			found.except = append(found.except, name)
		} else {
			found.only = append(found.only, name)
		}
		i += 4
		if i+1 >= len(tokens) || tokens[i].text != tokens[i+1].text || !tokens[i].is("&") && !tokens[i].is("|") {
			break
		}
		if joiner != "" && joiner != tokens[i].text {
			return platforms{}
		}
		joiner = tokens[i].text
		i += 2
	}
	mixed := len(found.only) > 0 && len(found.except) > 0
	if mixed || joiner == "&" && len(found.only) > 0 || joiner == "|" && len(found.except) > 0 {
		return platforms{}
	}
	return found
}

type conditionalBlock struct {
	branch  platforms
	earlier platforms
	chained bool
}

type conditionalBlocks []conditionalBlock

func (b *conditionalBlocks) read(directive []manifestToken) {
	if len(directive) == 0 {
		return
	}
	depth := len(*b)
	switch {
	case directive[0].is("if"):
		branch := conditionAt(directive[1:])
		*b = append(*b, conditionalBlock{branch: branch, earlier: branch})
	case depth == 0:
	case directive[0].is("elseif"):
		top := &(*b)[depth-1]
		top.branch, top.chained = conditionAt(directive[1:]), true
		top.earlier = top.earlier.or(top.branch)
	case directive[0].is("else"):
		top := &(*b)[depth-1]
		top.branch = platforms{except: top.earlier.only}
		if !top.chained {
			top.branch.only = top.earlier.except
		}
	case directive[0].is("endif"):
		*b = (*b)[:depth-1]
	}
}

func (b conditionalBlocks) current() platforms {
	for _, block := range slices.Backward(b) {
		if !block.branch.any() {
			return block.branch
		}
	}
	return platforms{}
}
