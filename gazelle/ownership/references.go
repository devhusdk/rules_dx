package ownership

import (
	"errors"
	"io/fs"
	"maps"
	"path"
	"regexp"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/pkl"
)

type referencesFunc func(c *config.Config, file string, content []byte) []string

func (f family) imports(args language.GenerateArgs, r *rule.Rule, rep common.Reporter) any {
	if f.references == nil {
		return nil
	}
	var files []common.SourceFile
	for _, src := range common.LocalSources(args.File, r, "srcs") {
		if content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, src); ok {
			files = append(files, common.SourceFile{Name: src, Content: content})
		}
	}
	return f.referenced(args, r, files)
}

func (f family) referenced(args language.GenerateArgs, r *rule.Rule, files []common.SourceFile) common.ImportSet {
	if f.plan != nil {
		f.plan(args, r, files)
	}
	found := make(map[string]bool)
	for _, file := range files {
		for _, name := range f.references(args.Config, path.Join(args.Rel, file.Name), file.Content) {
			found[name] = true
		}
	}
	for _, file := range files {
		delete(found, path.Join(args.Rel, file.Name))
	}
	return common.ImportSet{Names: slices.Sorted(maps.Keys(found)), Optional: true}
}

func adoptReferences(args language.GenerateArgs, rep common.Reporter, families []family, also func(*rule.Rule, []common.SourceFile)) {
	for _, f := range families {
		if f.references == nil {
			continue
		}
		rep.Adopt(common.Adoption{
			Kinds: map[string]rule.KindInfo{f.kind: referencedKinds()[f.kind]},
			Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
				if also != nil {
					also(r, files)
				}
				return common.SourceImports{Imports: f.referenced(args, r, files), Partial: true}
			},
		})
	}
}

var referencedKinds = sync.OnceValue(kinds)

func inRepository(file string) bool { return file != ".." && !strings.HasPrefix(file, "../") }

func walkRoot(dir string) string {
	if dir == "." {
		return ""
	}
	return dir
}

var pklGrammar = sync.OnceValue(func() *ts.Language { return pkl.Language() })

var (
	pklScheme  = regexp.MustCompile(`^(?:[A-Za-z][A-Za-z0-9+.-]*:|[@/])`)
	pklImports = []string{"extendsOrAmendsClause", "importClause", "importExpr", "importGlobClause"}
)

func pklReferences(c *config.Config, file string, content []byte) []string {
	tree := treesitter.Parse(pklGrammar(), content)
	defer tree.Release()
	if tree.Root == nil {
		return nil
	}
	var out []string
	tree.Walk(tree.Root, func(n *treesitter.Node) bool {
		if !slices.Contains(pklImports, tree.Type(n)) {
			return true
		}
		module := tree.FirstChild(n, "stringConstant")
		if module == nil {
			return true
		}
		name := strings.Trim(tree.Text(module), `#"`)
		switch {
		case pklScheme.MatchString(name):
		case strings.HasPrefix(tree.Text(n), "import*"):
			out = append(out, pklGlob(c, path.Dir(file), name)...)
		case name == "..." || strings.HasPrefix(name, ".../"):
			if found := pklAncestor(c, file, strings.TrimPrefix(strings.TrimPrefix(name, "..."), "/")); found != "" {
				out = append(out, found)
			}
		default:
			if module := path.Join(path.Dir(file), name); inRepository(module) {
				out = append(out, module)
			}
		}
		return true
	})
	return out
}

func pklAncestor(c *config.Config, file, name string) string {
	if name == "" {
		name = path.Base(file)
	}
	for dir := path.Dir(file); dir != "."; {
		dir = path.Dir(dir)
		if found := path.Join(dir, name); inRepository(found) && common.IsFile(c, found) {
			return found
		}
	}
	return ""
}

func pklGlob(c *config.Config, dir, pattern string) []string {
	fixed, rest := dir, strings.Split(pattern, "/")
	for len(rest) > 1 && !strings.ContainsAny(rest[0], `*?[{\`) {
		fixed, rest = path.Join(fixed, rest[0]), rest[1:]
	}
	if !inRepository(fixed) {
		return nil
	}
	matcher, err := regexp.Compile("^" + pklGlobParts.ReplaceAllStringFunc(strings.Join(rest, "/"), pklGlobPart) + "$")
	if err != nil {
		return nil
	}
	root := walkRoot(fixed)
	below := strings.Contains(strings.Join(rest, "/"), "**")
	var out []string
	err = common.WalkDir(c, root, func(name string, d fs.DirEntry, err error) error {
		if err != nil {
			if !errors.Is(err, fs.ErrNotExist) {
				common.NoteSkipped(languageName, name, err)
			}
			return nil
		}
		inside := strings.TrimPrefix(strings.TrimPrefix(name, root), "/")
		if d.IsDir() {
			if inside != "" && !below && strings.Count(inside, "/")+1 >= len(rest) {
				return fs.SkipDir
			}
			return nil
		}
		if matcher.MatchString(inside) {
			out = append(out, name)
		}
		return nil
	})
	if err != nil {
		common.NoteSkipped(languageName, root, err)
	}
	return out
}

var pklGlobParts = regexp.MustCompile(`\\.|\*\*|\[!?[^\]]*\]|[^\\]`)

func pklGlobPart(part string) string {
	switch {
	case part == "**":
		return ".*"
	case part == "*":
		return "[^/]*"
	case part == "?":
		return "[^/]"
	case part == "{":
		return "(?:"
	case part == "}":
		return ")"
	case part == ",":
		return "|"
	case strings.HasPrefix(part, "[!"):
		return "[^" + part[2:]
	case len(part) > 1 && part[0] == '[':
		return part
	}
	return regexp.QuoteMeta(strings.TrimPrefix(part, `\`))
}
