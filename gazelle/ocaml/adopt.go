package ocaml

import (
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var loadsPlugins = regexp.MustCompile(`\bDynlink\b|\bTopdirs\b|\bToploop\b`)

func namedByDx(name, stem string) bool {
	return name == stem || name == stem+clashSuffix
}

func defaultMain(args language.GenerateArgs, r *rule.Rule) []string {
	main := path.Base(r.Name()) + sourceExt
	if r.Kind() == ModuleKind || r.Attr("main") != nil || !common.IsFile(args.Config, path.Join(args.Rel, main)) {
		return nil
	}
	return []string{main}
}

func setSignature(args language.GenerateArgs, r *rule.Rule, impl string, present bool) {
	switch sig, local := common.LocalSource(args.Rel, r.AttrString("sig")); {
	case r.Attr("sig") == nil && present:
		r.SetAttr("sig", impl+"i")
	case local && sig == impl+"i" && !present:
		r.DelAttr("sig")
	}
}

func adoption(args language.GenerateArgs, rep common.Reporter, stubs func() stubLibraries) common.Adoption {
	return common.Adoption{
		Kinds: map[string]rule.KindInfo{ModuleKind: ocamlKinds[ModuleKind], BinaryKind: ocamlKinds[BinaryKind], TestKind: ocamlKinds[TestKind]},
		Also:  func(r *rule.Rule) []string { return defaultMain(args, r) },
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			var out common.SourceImports
			var refs []common.ImportRef
			old := common.ExistingRule(args.File, r.Kind(), r.Name())
			prelude := preludeOf(args.File, old)
			for _, file := range files {
				out.Partial = out.Partial || loadsPlugins.Match(file.Content)
				if strings.HasSuffix(file.Name, interfaceExt) {
					refs = mergeRefs(refs, ParseInterface(file.Content, prelude))
					continue
				}
				if !strings.HasSuffix(file.Name, sourceExt) {
					out.Partial = true
					continue
				}
				written := r.Attr("sig") != nil
				setSignature(args, r, file.Name, common.IsFile(args.Config, path.Join(args.Rel, file.Name+"i")))
				sig := ""
				if !written && r.Attr("sig") != nil {
					sig = file.Name + "i"
				}
				module, unread, err := readModule(args, lexers{}, file.Name, sig, prelude)
				if err != nil {
					common.FailRead(rep.Fail, languageName, args.Rel, unread, err)
				}
				refs = mergeRefs(refs, module.refs)
				linkStubs(args, r, module.externals, stubs)
			}
			own := ""
			if r.Kind() == ModuleKind {
				own = moduleName(r, r.Name())
			}
			for _, ref := range refs {
				out.Mentioned = append(out.Mentioned, ref.Root)
			}
			out.Imports = common.WrapRefImportSet(slices.DeleteFunc(refs, func(ref common.ImportRef) bool { return ref.Root == own }))
			r.SetPrivateAttr(writtenKey, writtenRule{deps: common.ExprSources(args.File, old.Attr("deps"))})
			return out
		},
	}
}
