package cc

import (
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/merger"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	textualHdrs  = "textual_hdrs"
	extraInputs  = "additional_compiler_inputs"
	buildFile    = "BUILD"
	bazelBuild   = "BUILD.bazel"
	sourcesField = "srcs"
)

var textualExts = []string{".inc", ".inl", ".ipp", ".tpp", ".tcc"}

func isTextual(name string) bool { return slices.Contains(textualExts, path.Ext(name)) }

func packageFile(dir, rel, include string) (string, bool) {
	candidates := []string{path.Clean(include)}
	if below, ok := strings.CutPrefix(path.Clean(include), rel+"/"); ok {
		candidates = append(candidates, below)
	}
	for _, name := range candidates {
		if name == ".." || strings.HasPrefix(name, "../") || path.IsAbs(name) || inSubpackage(dir, name) {
			continue
		}
		if info, err := os.Stat(filepath.Join(dir, name)); err == nil && info.Mode().IsRegular() {
			return name, true
		}
	}
	return "", false
}

func inSubpackage(dir, name string) bool {
	for sub := path.Dir(name); sub != "."; sub = path.Dir(sub) {
		for _, file := range []string{buildFile, bazelBuild} {
			if info, err := os.Stat(filepath.Join(dir, sub, file)); err == nil && !info.IsDir() {
				return true
			}
		}
	}
	return false
}

func includedSource(args language.GenerateArgs, from, include string) (string, bool) {
	if !IsSource(include) || !strings.HasPrefix(path.Join(from, include), "../") {
		return "", false
	}
	target := path.Join(args.Rel, from, include)
	if strings.HasPrefix(target, "../") {
		return "", false
	}
	info, err := os.Stat(filepath.Join(args.Config.RepoRoot, filepath.FromSlash(target)))
	return target, err == nil && info.Mode().IsRegular()
}

func expandTextual(args language.GenerateArgs, parsed lexCache, content []byte) (files, imports, inputs []string) {
	seen := make(map[string]bool)
	var visit func(content []byte, from string)
	visit = func(content []byte, from string) {
		lex := parsed.get(content)
		for _, include := range lex.resolvableIncludes(args.Config) {
			if target, ok := includedSource(args, from, include); ok && slices.Contains(lex.quoted, include) {
				input := includedLabel(target)
				if !slices.Contains(inputs, input) {
					inputs = append(inputs, input)
					if nested, err := common.ReadSource(filepath.Join(args.Config.RepoRoot, filepath.FromSlash(target))); err != nil {
						common.ReportUnread(languageName, args.Rel, target, err)
					} else {
						visit(nested, path.Join(from, path.Dir(include)))
					}
				}
				continue
			}
			if isTextual(include) {
				file, ok := "", false
				if slices.Contains(lex.quoted, include) {
					file, ok = packageFile(args.Dir, args.Rel, path.Join(from, include))
				}
				if !ok {
					file, ok = packageFile(args.Dir, args.Rel, include)
				}
				if ok {
					if !seen[file] {
						seen[file] = true
						if nested, err := common.ReadSource(filepath.Join(args.Dir, file)); err != nil {
							common.ReportUnread(languageName, args.Rel, file, err)
						} else {
							visit(nested, path.Dir(file))
						}
					}
					continue
				}
			}
			if !slices.Contains(imports, include) {
				imports = append(imports, include)
			}
		}
	}
	visit(content, ".")
	slices.Sort(imports)
	slices.Sort(inputs)
	for file := range seen {
		files = append(files, file)
	}
	slices.Sort(files)
	return files, imports, inputs
}

func textualFiles(args language.GenerateArgs, parsed lexCache, contents map[string][]byte) []string {
	var all []string
	for _, content := range contents {
		files, _, _ := expandTextual(args, parsed, content)
		all = common.UnionStrings(all, files)
	}
	return all
}

func addIncludedSources(args language.GenerateArgs, r *rule.Rule, parsed lexCache, content []byte) {
	files, _, inputs := expandTextual(args, parsed, content)
	if len(files) > 0 {
		r.SetAttr(sourcesField, common.UnionStrings(r.AttrStrings(sourcesField), files))
	}
	if len(inputs) > 0 {
		r.SetAttr(extraInputs, common.UnionStrings(r.AttrStrings(extraInputs), inputs))
	}
}

func setCompilerInputs(args language.GenerateArgs, r *rule.Rule, parsed lexCache, contents map[string][]byte) {
	var all []string
	for _, content := range contents {
		_, _, inputs := expandTextual(args, parsed, content)
		all = common.UnionStrings(all, inputs)
	}
	slices.Sort(all)
	setListed(args, r, extraInputs, all, goneInput)
}

func goneInput(name string) bool { return strings.HasSuffix(name, includedSuffix) }

func setTextualHeaders(args language.GenerateArgs, r *rule.Rule, parsed lexCache, contents map[string][]byte) {
	setListed(args, r, textualHdrs, textualFiles(args, parsed, contents), goneTextual(args))
}

func goneTextual(args language.GenerateArgs) func(name string) bool {
	return func(name string) bool {
		if !isTextual(name) || strings.ContainsAny(name, ":@") || slices.Contains(args.GenFiles, name) {
			return false
		}
		_, exists := packageFile(args.Dir, args.Rel, name)
		return !exists
	}
}

func setListed(args language.GenerateArgs, r *rule.Rule, attr string, files []string, stale func(name string) bool) {
	if args.File != nil {
		if old, err := merger.Match(args.File.Rules, r, ccKinds[r.Kind()], nil); err == nil && old != nil && old.Attr(attr) != nil {
			if _, literal := old.Attr(attr).(*build.ListExpr); !literal {
				r.SetAttr(attr, old.Attr(attr))
				return
			}
			files = common.UnionStrings(slices.DeleteFunc(old.AttrStrings(attr), stale), files)
			slices.Sort(files)
		}
	}
	if len(files) > 0 {
		r.SetAttr(attr, files)
	}
}
