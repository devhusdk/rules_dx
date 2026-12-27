package dart

import (
	"maps"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	sourceExt     = ".dart"
	packageScheme = "package:"
	libDir        = "lib"
	binarySuffix  = "_bin"
)

var (
	dartPath     = regexp.MustCompile(`(?:package:)?[\w./-]+\.dart\b`)
	computedLoad = regexp.MustCompile(`\bspawnUri\b|\bdart:mirrors\b|\$[\w{][^'"\n]*\.dart\b|['"]\.dart\b|package:[\w./-]*(?:\$|/['"])`)
)

func isLibrary(kind string) bool { return kind == LibraryKind || kind == FlutterLibraryKind }

func isTest(kind string) bool { return kind == TestKind || kind == FlutterTestKind }

func isProgram(kind string) bool { return kind == BinaryKind || isTest(kind) }

func leftForLibrary(owners *common.Owners, files []string, name string) []string {
	return owners.Left(owners.Left(files, LibraryKind, name), FlutterLibraryKind, name)
}

func defaultMain(args language.GenerateArgs, r *rule.Rule) string {
	dir := "bin"
	if isTest(r.Kind()) {
		dir = "test"
	}
	for _, main := range []string{r.Name() + sourceExt, path.Join(dir, r.Name()+sourceExt)} {
		if common.IsFile(args.Config, path.Join(args.Rel, main)) {
			return main
		}
	}
	return ""
}

func mainsOf(args language.GenerateArgs, r *rule.Rule) []string {
	if !isProgram(r.Kind()) {
		return nil
	}
	if r.Attr("main") != nil {
		return common.LocalSources(args.File, r, "main")
	}
	if main := defaultMain(args, r); main != "" {
		return []string{main}
	}
	if srcs := common.LocalSources(args.File, r, "srcs"); len(srcs) == 1 {
		return srcs
	}
	return nil
}

func programNames(main string) []string {
	stem := strings.TrimSuffix(main, sourceExt)
	if tested, ok := strings.CutPrefix(stem, "test/"); ok && isTestFile(main) {
		return []string{strings.ReplaceAll(tested, "/", "_")}
	}
	if path.Dir(main) != "bin" {
		return nil
	}
	return []string{path.Base(stem), path.Base(stem) + binarySuffix}
}

func handNamedMains(args language.GenerateArgs) map[string]bool {
	mains, conventional := make(map[string]bool), make(map[string]bool)
	if args.File == nil {
		return mains
	}
	for _, r := range args.File.Rules {
		for _, main := range mainsOf(args, r) {
			if slices.Contains(programNames(main), r.Name()) {
				conventional[main] = true
			} else {
				mains[main] = true
			}
		}
	}
	maps.DeleteFunc(mains, func(main string, _ bool) bool { return conventional[main] })
	return mains
}

func generatedProgram(args language.GenerateArgs, r *rule.Rule) bool {
	return slices.ContainsFunc(mainsOf(args, r), func(main string) bool { return slices.Contains(programNames(main), r.Name()) })
}

func hasSource(args language.GenerateArgs, r *rule.Rule) bool {
	return common.HasSourceOnDisk(args, r) || slices.ContainsFunc(mainsOf(args, r), func(main string) bool {
		return common.IsFile(args.Config, path.Join(args.Rel, main))
	})
}

func mentionedFiles(rel, file string, content []byte) []string {
	var names []string
	for _, name := range dartPath.FindAllString(string(content), -1) {
		names = append(names, name)
		if !strings.HasPrefix(name, packageScheme) {
			names = append(names, path.Join(rel, path.Dir(file), name))
		}
	}
	return names
}

type adopter struct {
	args    language.GenerateArgs
	kinds   map[string]rule.KindInfo
	owners  *common.Owners
	library string
	joins   map[string][]string
	placed  map[string]bool
	shared  map[string]bool
	refused map[string]string
}

func newAdopter(args language.GenerateArgs, kinds map[string]rule.KindInfo) *adopter {
	return &adopter{args: args, kinds: kinds, owners: common.FileOwners(args, kinds), joins: make(map[string][]string), placed: make(map[string]bool), shared: make(map[string]bool), refused: make(map[string]string)}
}

func (a *adopter) inOwnLibrary(file string) bool {
	return a.shared[file] || slices.ContainsFunc(a.owners.Of(file), func(o common.Owner) bool { return o.Ours() && isLibrary(o.Kind) && o.Name != a.library })
}

func (a *adopter) isFile(file string) bool {
	return common.IsLocalPath(file) && common.IsFile(a.args.Config, path.Join(a.args.Rel, file))
}

func (a *adopter) inPackageLibrary(file string) bool {
	return strings.HasPrefix(file, libDir+"/") && a.isFile(file)
}

func (a *adopter) join(library string) {
	a.library = library
	if a.args.File == nil {
		return
	}
	var libraries, programs, asWritten []*rule.Rule
	for _, r := range a.args.File.Rules {
		switch {
		case r.ShouldKeep() || common.KeptAttr(r, "srcs"):
			if isLibrary(r.Kind()) || isProgram(r.Kind()) {
				asWritten = append(asWritten, r)
			}
		case isLibrary(r.Kind()) && r.Name() != library:
			libraries = append(libraries, r)
		case isProgram(r.Kind()) && !generatedProgram(a.args, r):
			programs = append(programs, r)
		}
	}
	for _, r := range slices.Concat(libraries, programs) {
		a.joins[r.Name()] = a.reached(r)
		if _, unread := common.ReadItems(a.args.File, r.Attr("srcs")); r.Attr("srcs") != nil && len(unread) > 0 {
			asWritten = append(asWritten, r)
			continue
		}
		for _, file := range a.joins[r.Name()] {
			a.placed[file] = true
			a.shared[file] = a.shared[file] || isLibrary(r.Kind())
		}
	}
	for _, r := range asWritten {
		for _, file := range a.reached(r) {
			if a.refused[file] == "" {
				a.refused[file] = r.Kind() + " " + strconv.Quote(r.Name())
			}
		}
	}
}

func (a *adopter) reached(r *rule.Rule) []string {
	own := a.owners.Where(func(o common.Owner) bool { return o.Ours() && o.Kind == r.Kind() && o.Name == r.Name() })
	for _, main := range mainsOf(a.args, r) {
		own[main] = true
	}
	var reached []string
	queue := slices.Sorted(maps.Keys(own))
	for i := 0; i < len(queue); i++ {
		if !a.isFile(queue[i]) {
			continue
		}
		content, err := common.ReadSource(filepath.Join(a.args.Dir, filepath.FromSlash(queue[i])))
		if err != nil {
			continue
		}
		directives, err := ParseDirectives(content)
		if err != nil {
			continue
		}
		for _, d := range directives {
			file := path.Join(path.Dir(queue[i]), d.URI)
			if strings.Contains(d.URI, ":") || own[file] || !a.isFile(file) || a.inPackageLibrary(file) || a.inOwnLibrary(file) ||
				nestedPackage(a.args, file) != "" || len(common.Placeable(a.args, a.kinds, []string{file})) == 0 {
				continue
			}
			own[file] = true
			reached, queue = append(reached, file), append(queue, file)
		}
	}
	return reached
}

func (a *adopter) adoption(rep common.Reporter) common.Adoption {
	return common.Adoption{
		Kinds:  dartKinds,
		Judged: []string{"package"},
		Also:   func(r *rule.Rule) []string { return mainsOf(a.args, r) },
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			joined := a.joins[r.Name()]
			if len(joined) > 0 {
				if mains := mainsOf(a.args, r); len(mains) == 1 && r.Attr("main") == nil && defaultMain(a.args, r) == "" {
					r.SetAttr("main", mains[0])
				}
				common.JoinSources(a.args, a.kinds, r, joined)
			}
			for _, name := range joined {
				content, err := common.ReadSource(filepath.Join(a.args.Dir, filepath.FromSlash(name)))
				if err != nil {
					common.FailRead(rep.Fail, languageName, a.args.Rel, name, err)
					continue
				}
				files = append(files, common.SourceFile{Name: name, Content: content})
			}
			out := common.SourceImports{Partial: len(joined) > 0}
			var refs []common.ImportRef
			for _, file := range files {
				directives, err := ParseDirectives(file.Content)
				if err != nil || !strings.HasSuffix(file.Name, sourceExt) {
					out.Partial = true
					continue
				}
				out.Partial = out.Partial || computedLoad.Match(file.Content)
				out.Mentioned = append(out.Mentioned, mentionedFiles(a.args.Rel, file.Name, file.Content)...)
				for _, d := range directives {
					if rest, ok := strings.CutPrefix(d.URI, packageScheme); ok {
						name, _, _ := strings.Cut(rest, "/")
						refs = append(refs, common.ImportRef{Spec: d.URI, Root: name})
						continue
					}
					target := path.Join(path.Dir(file.Name), d.URI)
					own := slices.ContainsFunc(files, func(f common.SourceFile) bool { return f.Name == target })
					if !own && (a.inPackageLibrary(target) || a.inOwnLibrary(target)) {
						target = path.Join(a.args.Rel, target)
						refs = append(refs, common.ImportRef{Spec: target, Root: target})
					}
				}
			}
			out.Imports = wrapRefs(refs)
			return out
		},
	}
}
