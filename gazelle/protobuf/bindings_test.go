package protobuf

import (
	"context"
	"os"
	"path"
	"path/filepath"
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/merger"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

func TestGoImportPath(t *testing.T) {
	cases := map[string]string{
		`option go_package = "example.com/a;apb";`: "example.com/a",
		`option go_package = 'example.com/b';`:     "example.com/b",
		`// option go_package = "x";`:              "",
		`syntax = "proto3";`:                       "",
	}
	for in, want := range cases {
		if got := Parse([]byte(in)).GoImportPath; got != want {
			t.Errorf("GoImportPath(%q) = %q, want %q", in, got, want)
		}
	}
}

func TestJavaPackage(t *testing.T) {
	cases := map[string]string{
		"package a.b;\noption java_package = \"com.x\";": "com.x",
		"// package no;\npackage a.b;":                   "a.b",
		`syntax = "proto3";`:                             "",
	}
	for in, want := range cases {
		if got := Parse([]byte(in)).JavaPackage; got != want {
			t.Errorf("JavaPackage(%q) = %q, want %q", in, got, want)
		}
	}
}

func TestCSharpNamespace(t *testing.T) {
	cases := map[string]string{
		"package a.b_c;\noption csharp_namespace = \"X.Y\";": "X.Y",
		"package a.b_c.v1x;": "A.BC.V1X",
		`syntax = "proto3";`: "",
	}
	for in, want := range cases {
		if got := Parse([]byte(in)).CSharpNamespace; got != want {
			t.Errorf("CSharpNamespace(%q) = %q, want %q", in, got, want)
		}
	}
}

func TestGenerateReadsEachSourceOnce(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "api")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	module := "bazel_dep(name = \"rules_go\")\nbazel_dep(name = \"rules_java\")\nbazel_dep(name = \"grpc-java\")\n"
	if err := os.WriteFile(filepath.Join(root, "MODULE.bazel"), []byte(module), 0o644); err != nil {
		t.Fatal(err)
	}
	for name, src := range map[string]string{
		"a.proto": "package api;\nservice Greeter {}\n",
		"b.proto": "package api;\noption go_package = \"example.com/api\";\noption java_package = \"com.x\";\n",
	} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	lang := common.MustAs[*protoLang](NewLanguage())
	c := &config.Config{RepoRoot: root}
	result := lang.generateRules(language.GenerateArgs{Config: c, Dir: dir, Rel: "api", RegularFiles: []string{"a.proto", "b.proto"}}, kinds, lang)
	var got []string
	f := rule.EmptyFile("api/BUILD.bazel", "api")
	for _, r := range result.Gen {
		got = append(got, r.Kind()+" "+r.Name())
		r.Insert(f)
	}
	if want := []string{LibraryKind + " api_proto", "go_proto_library api_go_proto", "java_proto_library api_java_proto", "java_grpc_library api_java_grpc"}; !slices.Equal(got, want) {
		t.Fatalf("generated %v, want %v", got, want)
	}
	if err := os.RemoveAll(dir); err != nil {
		t.Fatal(err)
	}
	var imports []string
	for _, spec := range lang.bindingImports(c, result.Gen[2], f) {
		imports = append(imports, spec.Imp)
	}
	if want := []string{"java:api", "java:api.A", "java:com.x", "java:com.x.B"}; !slices.Equal(imports, want) {
		t.Errorf("java imports = %v, want %v without reading the sources again", imports, want)
	}
}

func TestBindingImports(t *testing.T) {
	dir := t.TempDir()
	pkg := filepath.Join(dir, "api")
	if err := os.MkdirAll(pkg, 0o755); err != nil {
		t.Fatal(err)
	}
	src := "package api;\noption java_package = \"com.x\";\nservice Users {}\n"
	if err := os.WriteFile(filepath.Join(pkg, "user-name.proto"), []byte(src), 0o644); err != nil {
		t.Fatal(err)
	}
	c := &config.Config{RepoRoot: dir}
	f := rule.EmptyFile("api/BUILD.bazel", "api")
	lib := rule.NewRule(LibraryKind, "api_proto")
	lib.SetAttr("srcs", []string{"user-name.proto"})
	lib.Insert(f)

	binding := func(kind, attr string) *rule.Rule {
		r := rule.NewRule(kind, "api_x_proto")
		r.SetAttr(attr, []string{":api_proto"})
		if kind == goKind {
			r.SetAttr("proto", ":api_proto")
			r.SetAttr("importpath", "example.com/gen/api")
		}
		return r
	}
	cases := map[string][]string{
		goKind:       {"go:example.com/gen/api", "go_proto://api:api_proto"},
		pyKind:       {"python:api.user_name_pb2"},
		pyGRPCKind:   {"python:api.user_name_pb2_grpc"},
		javaKind:     {"java:com.x", "java:com.x.UserName"},
		javaGRPCKind: {"java:com.x.UsersGrpc"},
		ccKind:       {"cc:api/user-name.pb.h"},
		ccGRPCKind:   {"cc:api/user-name.grpc.pb.h"},
	}
	for kind, want := range cases {
		var got []string
		for _, spec := range common.MustAs[*protoLang](NewLanguage()).bindingImports(c, binding(kind, "deps"), f) {
			got = append(got, spec.Imp)
		}
		if !slices.Equal(got, want) {
			t.Errorf("%s imports = %v, want %v", kind, got, want)
		}
	}
}

func TestCSharpImportsIndexProtoLibrary(t *testing.T) {
	c := &config.Config{RepoRoot: t.TempDir(), RepoName: "repo"}
	f := rule.EmptyFile("api/BUILD.bazel", "api")
	lib := rule.NewRule(LibraryKind, "api_proto")
	lib.SetAttr("srcs", []string{"user.proto"})
	lib.Insert(f)
	cs := rule.NewRule(csKind, "api_proto_cs")
	cs.SetAttr("proto", ":api_proto")
	var got []string
	for _, spec := range common.MustAs[*protoLang](NewLanguage()).csImports(c, cs, f) {
		got = append(got, spec.Imp)
	}
	want := []string{"cs_proto:@repo//api:api_proto"}
	if !slices.Equal(got, want) {
		t.Errorf("imports = %v, want %v", got, want)
	}
}

func TestImportsOfBindingsOfAMappedLibrary(t *testing.T) {
	const build = `load("//:defs.bzl", "my_protobuf_library")

my_protobuf_library(
    name = "api_proto",
    srcs = ["user.proto"],
    data = [":crate"],
)

rust_proto_transform(
    name = "crate",
    crate_name = "renamed",
)
`
	root := t.TempDir()
	fixture.Write(t, root, "api/user.proto", "package api;\n")
	file, err := rule.LoadData("BUILD.bazel", "api", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	c := &config.Config{RepoRoot: root, KindMap: map[string]config.MappedKind{
		LibraryKind: {FromKind: LibraryKind, KindName: "my_protobuf_library", KindLoad: "//:defs.bzl"},
	}}
	for kind, want := range map[string]string{
		pyKind: "python:api.user_pb2", javaKind: "java:api", ccKind: "cc:api/user.pb.h", tsKind: "api/user_pb", csKind: "Api", rustKind: "renamed",
	} {
		r := rule.NewRule(kind, "api_binding")
		r.SetAttr("proto", ":api_proto")
		r.SetAttr("deps", []string{":api_proto"})
		specs := NewLanguage().Imports(c, r, file)
		if !slices.ContainsFunc(specs, func(spec resolve.ImportSpec) bool { return spec.Imp == want }) {
			t.Errorf("%s imports = %v, want %s", kind, specs, want)
		}
	}
	if got := file.Rules[0].Kind(); got != "my_protobuf_library" {
		t.Errorf("the library became %s", got)
	}
}

func TestBindings(t *testing.T) {
	module := "cargo = use_extension(\"@rules_dx//rust:extensions.bzl\", \"cargo\")\ncargo.from_cargo(name = \"crates\", cargo_lock = \"//:Cargo.lock\", cargo_toml = \"//:Cargo.toml\")\nuse_repo(cargo, \"crates\")\nuse_repo(repos, \"" + common.HubName("nuget") + "\")\n"
	for _, name := range []string{"rules_go", "rules_python", "rules_java", "rules_cc", "grpc-java", "grpc", "rules_dx", "aspect_rules_ts"} {
		module += "bazel_dep(name = \"" + name + "\")\n"
	}
	fixture.CheckBindings(t, NewLanguage, LibraryKind, "user.proto", map[string]string{
		"MODULE.bazel":          module,
		"tests/demo/user.proto": "package user;\noption go_package = \"example.com/user\";\nservice Users {}\n",
	})
}

func TestReportsUnreadableFiles(t *testing.T) {
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  []string
	}{
		{"missing", nil, nil},
		{"unreadable source", map[string]string{"api/user.proto/child": ""}, []string{"read user.proto: "}},
	} {
		for _, kind := range []string{csKind, javaKind} {
			t.Run(kind+" "+tc.name, func(t *testing.T) {
				root := t.TempDir()
				fixture.WriteAll(t, root, tc.files)
				f := rule.EmptyFile("api/BUILD.bazel", "api")
				lib := rule.NewRule(LibraryKind, "api_proto")
				lib.SetAttr("srcs", []string{"user.proto"})
				lib.Insert(f)
				binding := rule.NewRule(kind, "api_binding")
				binding.SetAttr("proto", ":api_proto")
				binding.SetAttr("deps", []string{":api_proto"})
				common.Errors.Reset()
				lang := NewLanguage()
				lang.Imports(&config.Config{RepoRoot: root}, binding, f)
				common.MustAs[language.LifecycleManager](lang).AfterResolvingDeps(context.Background())
				fixture.WantErrors(t, common.Messages(common.Errors.Take()), tc.want...)
			})
		}
	}
}

func TestBrokenModuleMattersOnlyWithProtos(t *testing.T) {
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  []string
	}{
		{"no protos", map[string]string{"pkg/demo/a.txt": ""}, nil},
		{"protos", map[string]string{"pkg/demo/a.proto": "package a;\n"}, []string{"(MODULE.bazel)"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var regular []string
			for name := range tc.files {
				regular = append(regular, path.Base(name))
			}
			tc.files["MODULE.bazel"] = "bazel_dep(\n"
			common.Errors.Reset()
			fixture.Generate(t, NewLanguage(), tc.files, regular)
			fixture.WantErrors(t, common.Messages(common.Errors.Take()), tc.want...)
		})
	}
}

func TestBindingDepsMatchWrittenLabels(t *testing.T) {
	l := NewLanguage()
	resolver := common.MustAs[resolve.Resolver](l)
	c := fixture.ResolverConfig(t, nil)
	c.RepoRoot, c.RepoName = t.TempDir(), "repo"
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return resolver })
	indexed := rule.EmptyFile("api/BUILD.bazel", "api")
	lib := rule.NewRule(LibraryKind, "user_proto")
	lib.SetAttr("srcs", []string{"user.proto"})
	lib.Insert(indexed)
	binding := rule.NewRule(csKind, "user_cs")
	binding.SetAttr("proto", ":user_proto")
	binding.Insert(indexed)
	fixture.Write(t, c.RepoRoot, "api/user.proto", "")
	for _, r := range indexed.Rules {
		index.AddRule(c, r, indexed)
	}
	index.Finish()
	for _, written := range []string{
		`":user_cs",`,
		`"user_cs",`,
		`"//api:user_cs",`,
		`"@//api:user_cs",`,
		`"@@//api:user_cs",`,
		`"@repo//api:user_cs",`,
		`"@//api:user_cs",  # keep`,
	} {
		t.Run(written, func(t *testing.T) {
			text := csKind + "(\n    name = \"cs\",\n    deps = [\n        \"" + csRuntime + "\",\n        " + written + "\n    ],\n)\n"
			file, err := rule.LoadData("BUILD.bazel", "api", []byte(text))
			if err != nil {
				t.Fatal(err)
			}
			want := string(file.Format())
			r := rule.NewRule(csKind, "cs")
			r.SetPrivateAttr(protoKey, rule.NewRule(LibraryKind, "app_proto"))
			resolver.Resolve(c, index, nil, r, common.WrapImportSet([]string{"api/user.proto"}), label.New("repo", "api", "cs"))
			merger.MergeFile(file, nil, []*rule.Rule{r}, merger.PostResolve, l.Kinds(), nil)
			if got := string(file.Format()); got != want {
				t.Errorf("merged to\n%s\nwant\n%s", got, want)
			}
		})
	}
}

func TestBindingDepNeedsOneBinding(t *testing.T) {
	binding := func(name string) string {
		return goKind + "(name = \"" + name + "\", importpath = \"example.com/user\", proto = \":user_proto\")\n"
	}
	for _, tc := range []struct{ name, bindings, want string }{
		{"none", "", "the protobuf_library has no Go binding; add option go_package to it"},
		{"one", binding("user_go"), ""},
		{"two", binding("user_go") + binding("other_go"), "//api:other_go, //api:user_go"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			l := NewLanguage()
			resolver := common.MustAs[resolve.Resolver](l)
			c := fixture.ResolverConfig(t, nil)
			c.RepoRoot = t.TempDir()
			fixture.Write(t, c.RepoRoot, "api/user.proto", "")
			file, err := rule.LoadData("api/BUILD.bazel", "api", []byte("protobuf_library(name = \"user_proto\", srcs = [\"user.proto\"])\n"+tc.bindings))
			if err != nil {
				t.Fatal(err)
			}
			index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return resolver })
			for _, r := range file.Rules {
				index.AddRule(c, r, file)
			}
			index.Finish()
			r := rule.NewRule(goKind, "app_go")
			r.SetPrivateAttr(protoKey, rule.NewRule(LibraryKind, "app_proto"))
			resolver.Resolve(c, index, nil, r, common.WrapImportSet([]string{"api/user.proto"}), label.New("", "app", "app_go"))
			if tc.want == "" {
				fixture.WantRefusals(t, l, nil)
				if got := r.AttrStrings("deps"); !slices.Equal(got, []string{"//api:user_go"}) {
					t.Errorf("deps = %v, want //api:user_go", got)
				}
				return
			}
			got := fixture.Refusal(t, l)
			fixture.WantRefusal(t, got, "api/user.proto")
			fixture.WantRefusal(t, got, tc.want)
			if r.Attr("deps") != nil {
				t.Errorf("deps = %v, want none", r.AttrStrings("deps"))
			}
		})
	}
}

func TestGeneratedBindingDepsMatchWrittenLabels(t *testing.T) {
	for _, written := range []string{
		`"api_proto",`,
		`"@//api:api_proto",`,
		`"@repo//api:api_proto",`,
		`"api_proto",  # keep`,
		`"@@//api:api_proto",  # keep`,
	} {
		t.Run(written, func(t *testing.T) {
			l := NewLanguage()
			args := fixture.Args(t, "api", map[string]string{
				"MODULE.bazel":   "bazel_dep(name = \"rules_python\")\n",
				"api/user.proto": "package api;\n",
			}, []string{"user.proto"})
			args.Config.RepoName = "repo"
			result := l.GenerateRules(args)
			i := slices.IndexFunc(result.Gen, func(r *rule.Rule) bool { return r.Kind() == pyKind })
			if i < 0 {
				t.Fatalf("no %s generated", pyKind)
			}
			r := result.Gen[i]
			text := pyKind + "(\n    name = \"" + r.Name() + "\",\n    visibility = [\"//visibility:public\"],\n    deps = [\n        " + written + "\n    ],\n)\n"
			file, err := rule.LoadData("BUILD.bazel", "api", []byte(text))
			if err != nil {
				t.Fatal(err)
			}
			want := string(file.Format())
			merger.MergeFile(file, nil, []*rule.Rule{r}, merger.PreResolve, l.Kinds(), nil)
			common.MustAs[resolve.Resolver](l).Resolve(args.Config, nil, nil, r, result.Imports[i], label.New("repo", "api", r.Name()))
			merger.MergeFile(file, nil, []*rule.Rule{r}, merger.PostResolve, l.Kinds(), nil)
			if got := string(file.Format()); got != want {
				t.Errorf("merged to\n%s\nwant\n%s", got, want)
			}
		})
	}
}

func TestResolvedDepsFillInConstants(t *testing.T) {
	const resolve = "# gazelle:resolve protobuf dep/dep.proto //dep\n# gazelle:resolve protobuf win/win.proto //win\n"
	for _, tc := range []struct{ name, top, deps, want string }{
		{"list", "", `["//win:win"]`, `["//dep", "//win"]`},
		{"constant", "COMMON = [\"//hand:x\"]\n", `COMMON`, `COMMON + ["//dep", "//win"]`},
		{"constant with a dep", "COMMON = [\"@//dep\"]\n", `COMMON + ["//hand:x"]`, `COMMON + ["//hand:x", "//win"]`},
		{"loaded constant", "load(\"//:x.bzl\", \"COMMON\")\n", `COMMON`, `COMMON`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.CheckMergedDeps(t, NewLanguage, map[string]string{"app.proto": "syntax = \"proto3\";\nimport \"dep/dep.proto\";\nimport \"win/win.proto\";\n"},
				tc.top+resolve+"\nprotobuf_library(\n    name = \"app_proto\",\n    srcs = [\"app.proto\"],\n    deps = "+tc.deps+",\n)\n", tc.want)
		})
	}
}

func TestDepOnTheProtoLibraryOfAnotherProject(t *testing.T) {
	fixture.CheckMergedDeps(t, NewLanguage, map[string]string{
		"a.proto": "syntax = \"proto3\";\n",
		"b.proto": "syntax = \"proto3\";\nimport \"app/a.proto\";\n",
	}, "load(\"@protobuf//bazel:proto_library.bzl\", \"proto_library\")\n\nproto_library(\n    name = \"theirs\",\n    srcs = [\"a.proto\"],\n)\n", `[":theirs"]`)
}
