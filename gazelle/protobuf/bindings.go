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
	pyKind   = "py_proto_library"
	javaKind = "java_proto_library"
	ccKind   = "cc_proto_library"

	pyGRPCKind   = "python_grpc_library"
	javaGRPCKind = "java_grpc_library"
	ccGRPCKind   = "cc_grpc_library"

	javaModule = "rules_java"
)

type binding struct {
	module string
	kind   string
	infix  string
	defs   string
	grpc   *grpcBinding
}

type grpcBinding struct {
	module string
	kind   string
	defs   string
	match  string
	attrs  func(proto, binding string) map[string]any
}

var bindings = []binding{
	{"rules_go", goKind, "_go", "@rules_go//proto:def.bzl", nil},
	{"rules_python", pyKind, "_py", "@protobuf//bazel:py_proto_library.bzl", &grpcBinding{
		"rules_dx", pyGRPCKind, "@rules_dx//python:grpc.bzl", "proto",
		func(proto, binding string) map[string]any {
			return map[string]any{"proto": proto, "py_proto": binding}
		},
	}},
	{javaModule, javaKind, "_java", "@protobuf//bazel:java_proto_library.bzl", &grpcBinding{
		"grpc-java", javaGRPCKind, "@grpc-java//:java_grpc_library.bzl", "srcs",
		func(proto, binding string) map[string]any {
			return map[string]any{"srcs": []string{proto}, "deps": []string{binding}}
		},
	}},
	{"rules_cc", ccKind, "_cc", "@protobuf//bazel:cc_proto_library.bzl", &grpcBinding{
		"grpc", ccGRPCKind, "@grpc//bazel:cc_grpc_library.bzl", "srcs",
		func(proto, binding string) map[string]any {
			return map[string]any{"srcs": []string{proto}, "deps": []string{binding}, "grpc_only": true}
		},
	}},
}

const grpcSuffix = "_grpc"

func bindingKinds() map[string]rule.KindInfo {
	kinds := map[string]rule.KindInfo{}
	for _, b := range bindings {
		attrs := map[string]bool{"deps": true}
		attr := "deps"
		if b.kind == goKind {
			attrs = map[string]bool{"proto": true, "importpath": true, "compilers": true, "deps": true}
			attr = "proto"
		}
		info := rule.KindInfo{
			MatchAttrs:     []string{attr},
			NonEmptyAttrs:  map[string]bool{attr: true},
			MergeableAttrs: attrs,
		}
		if b.kind == goKind {
			info.ResolveAttrs = map[string]bool{"deps": true}
		}
		kinds[b.kind] = info
		if b.grpc != nil {
			grpcAttrs := map[string]bool{}
			for attr := range b.grpc.attrs("", "") {
				grpcAttrs[attr] = true
			}
			if b.kind == pyKind {
				grpcAttrs[grpcioAttr] = true
			}
			kinds[b.grpc.kind] = rule.KindInfo{
				MatchAttrs:     []string{b.grpc.match},
				NonEmptyAttrs:  map[string]bool{b.grpc.match: true},
				MergeableAttrs: grpcAttrs,
			}
		}
	}
	return kinds
}

func bindingKindDefs() map[string]string {
	defs := map[string]string{}
	for _, b := range bindings {
		defs[b.kind] = b.defs
		if b.grpc != nil {
			defs[b.grpc.kind] = b.grpc.defs
		}
	}
	return defs
}

func usedModules(repoRoot string) map[string]bool {
	deps := common.ModuleDeps(repoRoot)
	if deps[javaModule] || !common.ModuleRepos(repoRoot)[common.HubName("maven")] {
		return deps
	}
	deps = maps.Clone(deps)
	deps[javaModule] = true
	return deps
}

func addBindings(args language.GenerateArgs, result language.GenerateResult, files fileCache) language.GenerateResult {
	deps := usedModules(args.Config.RepoRoot)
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
			if b.kind == goKind {
				if proto.GoImportPath == "" {
					continue
				}
				r.SetAttr("proto", ":"+lib.Name())
				r.SetPrivateAttr(protoKey, lib)
				r.SetAttr("importpath", proto.GoImportPath)
				if proto.HasService {
					r.SetAttr("compilers", goGRPCCompilers)
				}
				add(r, result.Imports[i])
				continue
			}
			r.SetAttr("deps", []string{":" + lib.Name()})
			add(r, nil)
			if b.grpc != nil && deps[b.grpc.module] && proto.HasService {
				g := rule.NewRule(b.grpc.kind, base+b.infix+grpcSuffix)
				for attr, value := range b.grpc.attrs(":"+lib.Name(), ":"+r.Name()) {
					g.SetAttr(attr, value)
				}
				if b.kind == pyKind {
					setGrpcio(args, g)
				}
				add(g, nil)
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
			if b.grpc != nil {
				stale[b.grpc.kind+"\x00"+base+b.infix+grpcSuffix] = true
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
	grpcioAttr    = "grpc"
	grpcioName    = "grpcio"
	defaultGrpcio = "@pypi//grpcio"
)

func setGrpcio(args language.GenerateArgs, r *rule.Rule) {
	locked, _ := common.ExternalLabels(args.Config, keyPython, grpcioName)
	written := writtenAttr(args.File, r, grpcioAttr)
	if written != nil && (len(locked) != 1 || !isHubGrpcio(written)) {
		r.SetAttr(grpcioAttr, written)
		return
	}
	if len(locked) == 1 && locked[0].String() != defaultGrpcio {
		r.SetAttr(grpcioAttr, locked[0].String())
	}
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

var goGRPCCompilers = []string{"@rules_go//proto:go_proto", "@rules_go//proto:go_grpc_v2"}

var goGRPCImports = []string{"google.golang.org/grpc", "google.golang.org/grpc/codes", "google.golang.org/grpc/status"}

func goGRPCDeps(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label) []string {
	if r.Attr("compilers") == nil {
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

func wrappedLibrary(r *rule.Rule, f *rule.File) *rule.Rule {
	name := r.AttrString("proto")
	for _, attr := range []string{"srcs", "deps"} {
		if listed := r.AttrStrings(attr); name == "" && len(listed) == 1 {
			name = listed[0]
		}
	}
	name = strings.TrimPrefix(name, ":")
	if lib := common.ExistingRule(f, LibraryKind, name); lib != nil {
		return lib
	}
	return common.ExistingRule(f, upstreamKind, name)
}

func (l *protoLang) bindingImports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	lib := wrappedLibrary(r, f)
	if lib == nil {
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
		add(keyGoProto, protoLabel(c, f.Pkg, lib.Name()))
		return specs
	}
	for _, src := range common.LocalSources(f, lib, "srcs") {
		stem := importPath(lib, f.Pkg, path.Join(f.Pkg, strings.TrimSuffix(src, path.Ext(src))))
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
