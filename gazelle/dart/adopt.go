package dart

import (
	"path"
	"regexp"
	"slices"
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

func inLibrary(owners *common.Owners, file string) bool {
	return slices.ContainsFunc(owners.Of(file), func(o common.Owner) bool { return o.Ours() && isLibrary(o.Kind) })
}

func inOwnLibrary(owners *common.Owners, file, conventional string) bool {
	return slices.ContainsFunc(owners.Of(file), func(o common.Owner) bool { return o.Ours() && isLibrary(o.Kind) && o.Name != conventional })
}

func leftForLibrary(owners *common.Owners, files []string, name string) []string {
	return owners.Left(owners.Left(files, LibraryKind, name), FlutterLibraryKind, name)
}

func mainsOf(args language.GenerateArgs, r *rule.Rule) []string {
	if !isProgram(r.Kind()) {
		return nil
	}
	if r.Attr("main") != nil {
		return common.LocalSources(args.File, r, "main")
	}
	dir := "bin"
	if isTest(r.Kind()) {
		dir = "test"
	}
	for _, main := range []string{r.Name() + sourceExt, path.Join(dir, r.Name()+sourceExt)} {
		if common.IsFile(args.Config, path.Join(args.Rel, main)) {
			return []string{main}
		}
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
	mains := make(map[string]bool)
	if args.File == nil {
		return mains
	}
	for _, r := range args.File.Rules {
		for _, main := range mainsOf(args, r) {
			if !slices.Contains(programNames(main), r.Name()) {
				mains[main] = true
			}
		}
	}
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

func adoption(args language.GenerateArgs, owners *common.Owners) common.Adoption {
	return common.Adoption{
		Kinds:  dartKinds,
		Judged: []string{"package"},
		Also:   func(r *rule.Rule) []string { return mainsOf(args, r) },
		Read: func(_ *rule.Rule, files []common.SourceFile) common.SourceImports {
			var out common.SourceImports
			var refs []common.ImportRef
			for _, file := range files {
				directives, err := ParseDirectives(file.Content)
				if err != nil || !strings.HasSuffix(file.Name, sourceExt) {
					out.Partial = true
					continue
				}
				out.Partial = out.Partial || computedLoad.Match(file.Content)
				out.Mentioned = append(out.Mentioned, mentionedFiles(args.Rel, file.Name, file.Content)...)
				for _, d := range directives {
					if rest, ok := strings.CutPrefix(d.URI, packageScheme); ok {
						name, _, _ := strings.Cut(rest, "/")
						refs = append(refs, common.ImportRef{Spec: d.URI, Root: name})
						continue
					}
					target := path.Join(path.Dir(file.Name), d.URI)
					own := slices.ContainsFunc(files, func(f common.SourceFile) bool { return f.Name == target })
					if !own && inLibrary(owners, target) {
						target = path.Join(args.Rel, target)
						refs = append(refs, common.ImportRef{Spec: target, Root: target})
					}
				}
			}
			out.Imports = wrapRefs(refs)
			return out
		},
	}
}
