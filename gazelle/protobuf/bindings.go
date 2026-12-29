package protobuf

import (
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const (
	goKind   = "go_proto_library"
	pyKind   = "python_proto_library"
	javaKind = "java_proto_library"
	ccKind   = "cc_proto_library"

	pyGRPCKind   = "python_grpc_library"
	javaGRPCKind = "java_grpc_library"
	kotlinKind   = "kotlin_proto_library"
	ccGRPCKind   = "cc_grpc_library"

	goModule     = "rules_go"
	pythonModule = "rules_python"
	javaModule   = "rules_java"
	kotlinModule = "rules_kotlin"
)

type binding struct {
	module     string
	kind       string
	infix      string
	defs       string
	companions []companion
}

type companion struct {
	kind    string
	defs    string
	attr    string
	tail    string
	service bool
	usable  func(args language.GenerateArgs, deps map[string]bool, r *rule.Rule) bool
}

func (c companion) name(base string) string { return base + c.tail }

var bindings = []binding{
	{goModule, goKind, "_go", "@rules_dx//go:proto.bzl", nil},
	{pythonModule, pyKind, "_py", "@rules_dx//python:proto.bzl", []companion{
		{pyGRPCKind, "@rules_dx//python:grpc.bzl", "py_proto", "_py_grpc", true, setGrpcio},
	}},
	{javaModule, javaKind, "_java", "@rules_dx//java:proto.bzl", []companion{
		{javaGRPCKind, "@rules_dx//java:grpc.bzl", "java_proto", "_java_grpc", true, setGrpcJava},
		{kotlinKind, "@rules_dx//kotlin:proto.bzl", "java_proto", "_kt" + suffix, false, hasKotlin},
	}},
	{"rules_cc", ccKind, "_cc", "@rules_dx//cc:proto.bzl", []companion{
		{ccGRPCKind, "@rules_dx//cc:grpc.bzl", "cc_proto", "_cc_grpc", true, hasGrpcCC},
	}},
}

func hasKotlin(_ language.GenerateArgs, deps map[string]bool, _ *rule.Rule) bool {
	return deps[kotlinModule]
}

func bindingKinds() map[string]rule.KindInfo {
	kinds := map[string]rule.KindInfo{}
	for _, b := range bindings {
		info := rule.KindInfo{
			MatchAttrs:     []string{"proto"},
			NonEmptyAttrs:  map[string]bool{"proto": true},
			MergeableAttrs: map[string]bool{"proto": true},
		}
		if b.kind == goKind {
			info.MergeableAttrs = map[string]bool{"proto": true, "importpath": true, grpcAttr: true, "deps": true}
			info.ResolveAttrs = map[string]bool{"deps": true}
		}
		kinds[b.kind] = info
		for _, c := range b.companions {
			kinds[c.kind] = rule.KindInfo{
				MatchAttrs:     []string{"proto"},
				NonEmptyAttrs:  map[string]bool{"proto": true},
				MergeableAttrs: map[string]bool{"proto": true, c.attr: true, grpcAttr: c.service && b.kind != ccKind},
			}
		}
	}
	return kinds
}

func isBindingKind(kind string) bool {
	_, ok := bindingKindDefs()[kind]
	return ok
}

func bindingKindDefs() map[string]string {
	defs := map[string]string{}
	for _, b := range bindings {
		defs[b.kind] = b.defs
		for _, c := range b.companions {
			defs[c.kind] = c.defs
		}
	}
	return defs
}

var ecosystems = map[string]string{goModule: "go", pythonModule: "python", javaModule: "maven"}

func usedModules(repoRoot string) map[string]bool {
	deps := maps.Clone(common.ModuleDeps(repoRoot))
	if deps == nil {
		deps = map[string]bool{}
	}
	for module, ecosystem := range ecosystems {
		if common.UsesExtension(repoRoot, ecosystem) {
			deps[module] = true
		}
	}
	return deps
}

func addBindings(args language.GenerateArgs, result language.GenerateResult, files fileCache, fail common.FailFunc) language.GenerateResult {
	deps := usedModules(args.Config.RepoRoot)
	if deps[javaModule] {
		kotlin, err := common.HasKotlinSources(args.Config, languageName, fail)
		if err != nil {
			fail(common.InPackage(args.Rel), "cannot look for Kotlin sources: %v", err)
		}
		deps[kotlinModule] = kotlin
	}
	libs := result.Gen
	desired := map[string]bool{}
	for i, lib := range libs {
		if lib.Kind() != LibraryKind {
			continue
		}
		add := func(r *rule.Rule, imp any) {
			common.InheritTestonly(args.File, kinds[LibraryKind], lib, r)
			r.SetAttr("visibility", []string{"//visibility:public"})
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, imp)
			desired[r.Kind()+"\x00"+r.Name()] = true
		}
		base := strings.TrimSuffix(lib.Name(), suffix)
		proto := files.library(args.Dir, lib)
		for _, b := range bindings {
			if !deps[b.module] {
				continue
			}
			r := rule.NewRule(b.kind, base+b.infix+suffix)
			r.SetAttr("proto", ":"+lib.Name())
			if b.kind == goKind {
				if proto.GoImportPath == "" {
					continue
				}
				r.SetPrivateAttr(protoKey, lib)
				r.SetAttr("importpath", proto.GoImportPath)
				if proto.HasService {
					r.SetAttr(grpcAttr, true)
				}
				add(r, result.Imports[i])
				continue
			}
			add(r, nil)
			for _, c := range b.companions {
				if c.service && !proto.HasService {
					continue
				}
				g := rule.NewRule(c.kind, c.name(base))
				g.SetAttr("proto", ":"+lib.Name())
				g.SetAttr(c.attr, ":"+r.Name())
				if c.usable(args, deps, g) {
					add(g, nil)
				}
			}
		}
	}
	if args.File == nil {
		return result
	}
	stale := map[string]bool{}
	for _, lib := range slices.Concat(libs, result.Empty) {
		if lib.Kind() != LibraryKind {
			continue
		}
		base := strings.TrimSuffix(lib.Name(), suffix)
		for _, b := range bindings {
			stale[b.kind+"\x00"+base+b.infix+suffix] = true
			for _, c := range b.companions {
				stale[c.kind+"\x00"+c.name(base)] = true
			}
		}
	}
	entries := common.NewEntries(args, kinds)
	for _, existing := range args.File.Rules {
		if key := existing.Kind() + "\x00" + existing.Name(); stale[key] && !desired[key] && entries.Unedited(existing) {
			result.Empty = append(result.Empty, rule.NewRule(existing.Kind(), existing.Name()))
		}
	}
	return result
}

const (
	grpcAttr      = "grpc"
	grpcioName    = "grpcio"
	defaultGrpcio = "@pypi//grpcio"
)

func setGrpcio(args language.GenerateArgs, _ map[string]bool, r *rule.Rule) bool {
	locked, _ := common.ExternalLabels(args.Config, keyPython, grpcioName)
	written := writtenAttr(args.File, r, grpcAttr)
	if written == nil && len(locked) == 0 && common.UsesExtension(args.Config.RepoRoot, keyPython) {
		return false
	}
	if written != nil && (len(locked) != 1 || !isHubGrpcio(written)) {
		r.SetAttr(grpcAttr, written)
		return true
	}
	if len(locked) == 1 && locked[0].String() != defaultGrpcio {
		r.SetAttr(grpcAttr, locked[0].String())
	}
	return true
}

var (
	grpcJavaPackages = []string{"io.grpc.protobuf", "io.grpc.stub"}
	defaultGrpcJava  = []string{"@maven//:io_grpc_grpc_protobuf", "@maven//:io_grpc_grpc_stub"}
	grpcJavaModule   = []string{"@grpc-java//api", "@grpc-java//protobuf", "@grpc-java//stub"}
)

func setGrpcJava(args language.GenerateArgs, deps map[string]bool, r *rule.Rule) bool {
	if written := writtenAttr(args.File, r, grpcAttr); written != nil {
		r.SetAttr(grpcAttr, written)
		return true
	}
	if locked, ok := lockedGrpcJava(args.Config); ok {
		if !slices.Equal(locked, defaultGrpcJava) {
			r.SetAttr(grpcAttr, locked)
		}
		return true
	}
	if deps["grpc-java"] {
		r.SetAttr(grpcAttr, grpcJavaModule)
		return true
	}
	return false
}

func lockedGrpcJava(c *config.Config) ([]string, bool) {
	var locked []string
	for _, pkg := range grpcJavaPackages {
		found, _ := common.ExternalLabels(c, "maven", pkg)
		if len(found) != 1 {
			return nil, false
		}
		locked = append(locked, found[0].String())
	}
	return locked, true
}

func hasGrpcCC(_ language.GenerateArgs, deps map[string]bool, _ *rule.Rule) bool {
	return deps["grpc"]
}

func isHubGrpcio(value build.Expr) bool {
	text, literal := value.(*build.StringExpr)
	if !literal {
		return false
	}
	l, err := label.Parse(text.Value)
	return err == nil && l.Repo != "" && l.Pkg == grpcioName && l.Name == grpcioName
}

func writtenAttr(f *rule.File, like *rule.Rule, attr string) build.Expr {
	if f == nil {
		return nil
	}
	for _, r := range f.Rules {
		if r.Kind() == like.Kind() && r.Name() == like.Name() {
			return r.Attr(attr)
		}
	}
	return nil
}

var goGRPCImports = []string{"google.golang.org/grpc", "google.golang.org/grpc/codes", "google.golang.org/grpc/status"}

func goGRPCDeps(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label) []string {
	if !r.AttrBool(grpcAttr) && r.Attr("compilers") == nil {
		return nil
	}
	var deps []string
	for _, imp := range goGRPCImports {
		if own, found := common.ChosenProvider(c, ix, r, from, keyGo, imp); found {
			deps = append(deps, own.Rel(from.Repo, from.Pkg).String())
			continue
		}
		external, _ := common.ExternalLabels(c, keyGo, imp)
		for _, dep := range external {
			deps = append(deps, dep.String())
		}
	}
	return deps
}

func pascalPackage(pkg string) string {
	parts := strings.Split(pkg, ".")
	for i, part := range parts {
		parts[i] = pascalCase(part)
	}
	return strings.Join(parts, ".")
}

func pascalCase(name string) string {
	var out strings.Builder
	upper := true
	for _, ch := range name {
		switch {
		case ch == '_':
			upper = true
		case upper:
			out.WriteString(strings.ToUpper(string(ch)))
			upper = false
		default:
			out.WriteRune(ch)
			upper = ch >= '0' && ch <= '9'
		}
	}
	return out.String()
}

const (
	keyGo      = "go"
	keyGoProto = "go_proto"
	keyCSProto = "cs_proto"
	keyLibrary = "library"
	keyPython  = "python"
	keyJava    = "java"
	keyCC      = "cc"
)

var crossKeys = map[string]string{"go": keyGo, "python": keyPython, "java": keyJava, "cc": keyCC}

func bindingKey(key, value string) string { return key + ":" + value }

func protoLabel(c *config.Config, pkg, name string) string {
	return label.New(c.RepoName, pkg, name).String()
}

func wrappedLibrary(c *config.Config, r *rule.Rule, f *rule.File) *rule.Rule {
	name := r.AttrString("proto")
	for _, attr := range []string{"srcs", "deps"} {
		if listed := r.AttrStrings(attr); name == "" && len(listed) == 1 {
			name = listed[0]
		}
	}
	name, sibling := common.SiblingName(c, f.Pkg, name)
	if !sibling {
		return nil
	}
	if lib := common.ExistingRule(f, LibraryKind, name); lib != nil {
		return lib
	}
	return common.ExistingRule(f, upstreamKind, name)
}

func (l *protoLang) bindingImports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	lib := wrappedLibrary(c, r, f)
	if lib == nil && r.Kind() != goKind {
		return nil
	}
	var specs []resolve.ImportSpec
	seen := map[string]bool{}
	add := func(key, value string) {
		imp := bindingKey(key, value)
		if value != "" && !seen[imp] {
			seen[imp] = true
			specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: imp})
		}
	}
	if r.Kind() == goKind {
		add(keyGo, r.AttrString("importpath"))
		if lib != nil {
			add(keyGoProto, protoLabel(c, f.Pkg, lib.Name()))
		}
		return specs
	}
	for _, src := range common.LocalSources(f, lib, "srcs") {
		stem := common.ImportPath(lib, f.Pkg, path.Join(f.Pkg, strings.TrimSuffix(src, path.Ext(src))))
		module := strings.NewReplacer("-", "_", "/", ".").Replace(stem)
		addClasses := func(file File, classes []string) {
			for _, class := range classes {
				if file.JavaPackage != "" {
					add(keyJava, file.JavaPackage+"."+class)
				}
			}
		}
		switch r.Kind() {
		case pyKind:
			add(keyPython, module+"_pb2")
		case pyGRPCKind:
			add(keyPython, module+"_pb2_grpc")
		case ccKind:
			add(keyCC, stem+".pb.h")
		case ccGRPCKind:
			add(keyCC, stem+".grpc.pb.h")
		case javaKind:
			file := l.source(c, f.Pkg, src)
			add(keyJava, file.JavaPackage)
			addClasses(file, file.Java.classes(src))
		case kotlinKind:
			file := l.source(c, f.Pkg, src)
			for _, message := range file.Java.Messages {
				add(keyJava, file.JavaPackage+"."+kotlinBuilder(message))
				add(keyJava, file.JavaPackage+"."+message+"Kt")
			}
		case javaGRPCKind:
			file := l.source(c, f.Pkg, src)
			addClasses(file, file.Java.grpcClasses())
		}
	}
	return specs
}

func (l *protoLang) CrossResolve(c *config.Config, ix *resolve.RuleIndex, imp resolve.ImportSpec, lang string) []resolve.FindResult {
	if (imp.Lang == "rust" || imp.Lang == "typescript" || imp.Lang == "csharp") && imp.Lang == lang {
		return ix.FindRulesByImport(imp, languageName)
	}
	key, ok := crossKeys[imp.Lang]
	if !ok {
		return nil
	}
	return ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: bindingKey(key, imp.Imp)}, languageName)
}

func kotlinBuilder(message string) string {
	return strings.ToLower(message[:1]) + message[1:]
}
