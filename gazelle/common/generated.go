package common

import (
	"iter"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

var sourceAttrs = []string{"srcs", "hdrs", "moc_hdrs", "main", "crate_root"}

func ruleSources(file *rule.File, r *rule.Rule) []string {
	var out []string
	for _, attr := range sourceAttrs {
		out = append(out, ExprSources(file, r.Attr(attr))...)
	}
	return out
}

func LocalSource(pkg, src string) (string, bool) {
	for _, prefix := range []string{":", "//" + pkg + ":"} {
		if name, ok := strings.CutPrefix(src, prefix); ok {
			return name, true
		}
	}
	return src, !strings.HasPrefix(src, "//") && !strings.HasPrefix(src, "@")
}

func LocalSources(file *rule.File, r *rule.Rule, attr string) []string {
	pkg := ""
	if file != nil {
		pkg = file.Pkg
	}
	var out []string
	for _, src := range ExprSources(file, r.Attr(attr)) {
		if name, ok := LocalSource(pkg, src); ok {
			out = append(out, name)
		}
	}
	return out
}

func Lists(file *rule.File, kinds map[string]rule.KindInfo, match func(src string) bool) bool {
	return file != nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		_, managed := kinds[r.Kind()]
		return managed && slices.ContainsFunc(r.AttrKeys(), func(attr string) bool {
			return slices.ContainsFunc(LocalSources(file, r, attr), match)
		})
	})
}

func sourceOnDisk(dir, src string) bool {
	_, err := os.Stat(filepath.Join(dir, filepath.FromSlash(src)))
	return err == nil
}

func BrokenSourceLinks(args language.GenerateArgs, r *rule.Rule) []string {
	var broken []string
	for _, src := range ruleSources(args.File, r) {
		name, local := LocalSource(args.Rel, src)
		_, err := os.Lstat(filepath.Join(args.Dir, filepath.FromSlash(name)))
		if local && err == nil && !sourceOnDisk(args.Dir, name) && !slices.Contains(broken, name) {
			broken = append(broken, name)
		}
	}
	return broken
}

func HasSourceOnDisk(args language.GenerateArgs, r *rule.Rule) bool {
	return slices.ContainsFunc(ruleSources(args.File, r), func(src string) bool {
		name, local := LocalSource(args.Rel, src)
		return local && sourceOnDisk(args.Dir, name)
	})
}

func OwnsByName(args language.GenerateArgs, libName string) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		if libName != "" && r.Name() == libName {
			return true
		}
		return len(ruleSources(args.File, r)) > 0 && !HasSourceOnDisk(args, r)
	}
}

func generatedSource(args language.GenerateArgs, skip map[string]rule.KindInfo) func(src string) bool {
	targets := make(map[string]bool)
	outputs := make(map[string]bool)
	for _, r := range args.File.Rules {
		_, skipped := skip[r.Kind()]
		targets[r.Name()] = !skipped
		for _, attr := range []string{"out", "outs"} {
			if expr := r.Attr(attr); expr != nil {
				build.Walk(expr, func(x build.Expr, _ []build.Expr) {
					if s, ok := x.(*build.StringExpr); ok {
						outputs[strings.TrimPrefix(s.Value, ":")] = true
					}
				})
			}
		}
	}
	return func(src string) bool {
		name, local := LocalSource(args.Rel, src)
		if !local || outputs[name] {
			return true
		}
		if generates, declared := targets[name]; declared {
			return name != src && generates
		}
		return name != src && !sourceOnDisk(args.Dir, name)
	}
}

func ListedFiles(args language.GenerateArgs, r *rule.Rule, attr string) []string {
	generated := generatedSource(args, nil)
	var files []string
	for _, src := range ExprSources(args.File, r.Attr(attr)) {
		if !generated(src) {
			name, _ := LocalSource(args.Rel, src)
			files = append(files, name)
		}
	}
	return files
}

func ConsumesGenerated(args language.GenerateArgs) func(*rule.Rule) bool {
	if args.File == nil {
		return func(*rule.Rule) bool { return false }
	}
	generated := generatedSource(args, nil)
	return func(r *rule.Rule) bool { return slices.ContainsFunc(ruleSources(args.File, r), generated) }
}

func regenerated(file *rule.File, gen []*rule.Rule) iter.Seq2[*rule.Rule, *rule.Rule] {
	return func(yield func(r, old *rule.Rule) bool) {
		if file == nil {
			return
		}
		existing := make(map[string]*rule.Rule, len(file.Rules))
		for _, r := range file.Rules {
			existing[r.Kind()+"\x00"+r.Name()] = r
		}
		for _, r := range gen {
			if old := existing[r.Kind()+"\x00"+r.Name()]; old != nil && !yield(r, old) {
				return
			}
		}
	}
}

func keepGeneratedSources(args language.GenerateArgs, kinds map[string]rule.KindInfo, gen []*rule.Rule) {
	if args.File == nil || len(gen) == 0 {
		return
	}
	generated := generatedSource(args, kinds)
	for r, old := range regenerated(args.File, gen) {
		for _, attr := range []string{"srcs", "hdrs"} {
			list, ok := r.Attr(attr).(*build.ListExpr)
			if !ok {
				continue
			}
			listed := make(map[string]bool, len(list.List))
			for _, src := range r.AttrStrings(attr) {
				name, _ := LocalSource(args.Rel, src)
				listed[name] = true
			}
			for _, src := range ExprSources(args.File, old.Attr(attr)) {
				if name, _ := LocalSource(args.Rel, src); !listed[name] && generated(src) {
					listed[name] = true
					list.List = append(list.List, &build.StringExpr{Value: src})
				}
			}
		}
	}
}

func GenruleOutputs(file *rule.File) map[string]bool {
	outs := make(map[string]bool)
	if file == nil {
		return outs
	}
	for _, r := range file.Rules {
		if r.Kind() == "genrule" {
			for _, out := range r.AttrStrings("outs") {
				outs[out] = true
			}
		}
	}
	return outs
}
