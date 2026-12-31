package common

import (
	"errors"
	"io/fs"
	"iter"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

var sourceAttrs = []string{"srcs", "hdrs", "moc_hdrs", "main", "crate_root", "src", "declaration_srcs", "sig"}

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

func ReadableSources(file *rule.File, r *rule.Rule, attr string) (sources []string, complete bool) {
	expr := r.Attr(attr)
	sources = LocalSources(file, r, attr)
	_, unread := ReadItems(file, expr)
	return sources, len(sources) == len(ExprSources(file, expr)) && !slices.ContainsFunc(unread, func(part build.Expr) bool {
		call, ok := part.(*build.CallExpr)
		return !ok || !callsNamed(call, "glob")
	})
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

func HasSourcesOnDisk(args language.GenerateArgs, r *rule.Rule) bool {
	srcs := ruleSources(args.File, r)
	return len(srcs) > 0 && AllMatch(srcs, func(src string) bool {
		name, local := LocalSource(args.Rel, src)
		return !local || sourceOnDisk(args.Dir, name)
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

func ListedFiles(args language.GenerateArgs, r *rule.Rule, attr string) []string {
	entries := NewEntries(args, nil)
	var files []string
	for _, src := range ExprSources(args.File, r.Attr(attr)) {
		if kind := entries.classify(src); kind != GeneratedEntry && kind != LabelEntry {
			name, _ := entries.localName(src)
			files = append(files, name)
		}
	}
	return files
}

func HasOwnMain(args language.GenerateArgs, kinds map[string]rule.KindInfo, r *rule.Rule, isEntry func(name string) bool) bool {
	if r == nil {
		return false
	}
	main := r.Attr("main")
	if _, literal := main.(*build.StringExpr); main != nil && !literal {
		return true
	}
	srcs := ExprSources(args.File, main)
	if len(srcs) == 0 {
		srcs = ExprSources(args.File, r.Attr("srcs"))
	}
	if len(srcs) != 1 {
		return false
	}
	name, _ := LocalSource(args.Rel, srcs[0])
	own := strings.Contains(name, "/") || !isEntry(name)
	entries := NewEntries(args, kinds)
	if entries.Gone(srcs[0]) {
		target, generated := strings.CutSuffix(r.Name(), BinaryName(""))
		return own && (!generated || !isEntry(target+path.Ext(name)) || entries.editedBinary(r, target))
	}
	return own || entries.classify(srcs[0]) != FileEntry
}

const GoTestDataDir = "testdata"

func GoTestData() rule.GlobValue {
	return rule.GlobValue{Patterns: []string{GoTestDataDir + "/**"}, AllowEmpty: true}
}

var RustTestDataDirs = []string{"testdata", "tests/data", "tests/fixtures", "tests/testdata"}

func IsGoTestData(value build.Expr) bool {
	glob, ok := rule.ParseGlobExpr(value)
	return ok && len(glob.Excludes) == 0 && slices.Equal(glob.Patterns, GoTestData().Patterns)
}

func IsOptionalGlob(value build.Expr) bool {
	glob, ok := rule.ParseGlobExpr(value)
	return ok && glob.AllowEmpty && len(glob.Excludes) == 0
}

func IsPlatformSelect(value build.Expr) bool {
	call, ok := value.(*build.CallExpr)
	if !ok || len(call.List) != 1 {
		return false
	}
	name, named := call.X.(*build.Ident)
	dict, keyed := call.List[0].(*build.DictExpr)
	if !named || name.Name != "select" || !keyed {
		return false
	}
	excludes := false
	for _, entry := range dict.List {
		key, text := entry.Key.(*build.StringExpr)
		list, listed := entry.Value.(*build.ListExpr)
		if !text || !listed || key.Value != AnyPlatform && !strings.HasPrefix(key.Value, OSConstraint) || len(list.List) > 1 {
			return false
		}
		if len(list.List) == 1 {
			item, quoted := list.List[0].(*build.StringExpr)
			if !quoted || item.Value != IncompatiblePlatform {
				return false
			}
			excludes = true
		}
	}
	return excludes
}

func SetOwnedAttr(r, old *rule.Rule, attr string, generated build.Expr, owns func(build.Expr) bool) {
	if old != nil && old.Attr(attr) != nil && !old.ShouldKeep() && !KeptAttr(old, attr) && owns(old.Attr(attr)) {
		old.DelAttr(attr)
	}
	if generated != nil {
		r.SetAttr(attr, generated)
	}
}

func IsRustTestData(value build.Expr) bool {
	glob, ok := rule.ParseGlobExpr(value)
	return ok && len(glob.Excludes) == 0 && !slices.ContainsFunc(glob.Patterns, func(pattern string) bool {
		dir, recursive := strings.CutSuffix(pattern, "/**")
		return !recursive || !slices.Contains(RustTestDataDirs, dir)
	})
}

func HasTestData(dir, sub string) (bool, error) {
	root := filepath.Join(dir, sub)
	found := false
	err := filepath.WalkDir(root, func(name string, entry fs.DirEntry, err error) error {
		switch {
		case errors.Is(err, fs.ErrNotExist) && name == root:
			return fs.SkipAll
		case err != nil:
			return err
		case !entry.IsDir():
			found = true
			return fs.SkipAll
		}
		for _, build := range []string{"BUILD.bazel", "BUILD"} {
			info, statErr := os.Stat(filepath.Join(name, build))
			switch {
			case statErr == nil && !info.IsDir():
				return fs.SkipDir
			case statErr != nil && !errors.Is(statErr, fs.ErrNotExist):
				return statErr
			}
		}
		return nil
	})
	return found, err
}

type attrCheck func(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool

func anyValue(language.GenerateArgs, *rule.Rule, build.Expr) bool { return true }

func onlyValue(want any) attrCheck {
	expr := rule.ExprFromValue(want)
	return func(_ language.GenerateArgs, _ *rule.Rule, value build.Expr) bool { return SameExpr(value, expr) }
}

func sortedSubsetOf(all []string) attrCheck {
	return func(_ language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		list, ok := value.(*build.ListExpr)
		if !ok {
			return false
		}
		next := 0
		for _, item := range list.List {
			text, isText := item.(*build.StringExpr)
			if !isText {
				return false
			}
			at := slices.Index(all[next:], text.Value)
			if at < 0 {
				return false
			}
			next += at + 1
		}
		return len(list.List) > 0
	}
}

func textValue(match func(args language.GenerateArgs, r *rule.Rule, value string) bool) attrCheck {
	return func(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
		text, ok := value.(*build.StringExpr)
		return ok && match(args, r, text.Value)
	}
}

func ofKinds(check attrCheck, kinds ...string) attrCheck {
	return func(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
		return slices.Contains(kinds, r.Kind()) && check(args, r, value)
	}
}

func anyOf(checks ...attrCheck) attrCheck {
	return func(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
		return slices.ContainsFunc(checks, func(check attrCheck) bool { return check(args, r, value) })
	}
}

var binaryAttrs = map[string]attrCheck{
	associatesAttr:       listsOwnModule,
	"isolated_typecheck": onlyValue(false),
	"main":               anyValue,
	"name":               anyValue,
	"testonly":           onlyValue(true),
	"tsconfig": textValue(func(args language.GenerateArgs, _ *rule.Rule, value string) bool {
		return strings.HasSuffix(value, ":tsconfig") || strings.HasSuffix(value, ":"+SpecConfigName) || namesTypesConfig(args, value)
	}),
}

func namesTypesConfig(args language.GenerateArgs, value string) bool {
	project, found, err := NearestTypesProject(args.Config, args.Rel)
	return err == nil && found && value == project.ConfigLabel(args.Config, args.Rel)
}

var rustCrateKinds = []string{"rust_library", "rust_binary", "rust_proc_macro", "rust_shared_library", "rust_static_library", "rust_test", "rust_bench", "rust_build_script"}

var omittedCrateFeatures = ofKinds(onlyValue([]string{}), "rust_build_script")

func defaultCrateFeatures(_ language.GenerateArgs, r *rule.Rule, _ build.Expr) bool {
	return slices.Contains(r.AttrStrings("crate_features"), "default")
}

func featuresOfTestedCrate(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
	if r.Kind() != "rust_test" || args.File == nil {
		return false
	}
	tests := func(crate *rule.Rule) bool {
		if r.Attr("crate") != nil {
			return IsSiblingLabel(args.Config, args.Rel, r.AttrString("crate"), crate.Name())
		}
		root := r.AttrString("crate_root")
		return root != "" && root == crate.AttrString("crate_root")
	}
	return slices.ContainsFunc(args.File.Rules, func(crate *rule.Rule) bool {
		features := crate.Attr("crate_features")
		return crate.Kind() != "rust_test" && slices.Contains(rustCrateKinds, crate.Kind()) && features != nil && tests(crate) && SameExpr(features, value)
	})
}

var rspecSetupFlags = []string{"-I", "--require"}

func runsOwnSpec(srcs, written []string) bool {
	if len(srcs) != 1 || len(written)%2 != 1 || written[0] != "$(rootpath "+srcs[0]+")" {
		return false
	}
	for i := 1; i < len(written); i += 2 {
		if !slices.Contains(rspecSetupFlags, written[i]) {
			return false
		}
	}
	return true
}

var notIdentifier = regexp.MustCompile(`\W+`)

var PHPUnitConfigs = []string{"phpunit.xml", "phpunit.dist.xml", "phpunit.xml.dist"}

var writtenAttrs = map[string]attrCheck{
	"alwayslink": func(_ language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
		return SameExpr(value, rule.ExprFromValue(true)) && (slices.Contains(r.AttrStrings("deps"), "@rules_dx//java:jni") ||
			slices.ContainsFunc(r.AttrKeys(), func(attr string) bool { return GeneratedAndroidAttr(attr, r.Attr(attr)) }))
	},
	"app": ofKinds(textValue(func(_ language.GenerateArgs, _ *rule.Rule, value string) bool {
		return strings.HasPrefix(value, ":")
	}), "elixir_binary", "erlang_binary", "erlang_escript_archive", "erlang_test"),
	"angular":         ofKinds(onlyValue(true), "typescript_test"),
	"app_description": anyValue,
	"app_module":      anyValue,
	"app_name":        anyValue,
	"app_version":     anyValue,
	"args": ofKinds(func(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool {
		return runsOwnSpec(ExprSources(args.File, r.Attr("srcs")), r.AttrStrings("args")) && SameExpr(value, rule.ExprFromValue(r.AttrStrings("args")))
	}, "ruby_test"),
	"aspect_hints":     func(_ language.GenerateArgs, r *rule.Rule, value build.Expr) bool { return hintsOwnConfig(r, value) },
	"browsers":         ofKinds(sortedSubsetOf(vitestEngines), "javascript_test", "typescript_test"),
	"bundle_id":        anyValue,
	"compile_data":     ofKinds(anyValue, rustCrateKinds...),
	"copied_resources": ofKinds(anyValue, swiftKinds...),
	"config": anyOf(textValue(func(_ language.GenerateArgs, _ *rule.Rule, value string) bool {
		return slices.Contains(JestConfigs, value)
	}), vitestSuffix("vitest_config", "vite_config"), textValue(isVitestConfig), textValue(isInheritedJestConfig), ofKinds(textValue(func(_ language.GenerateArgs, _ *rule.Rule, value string) bool {
		return slices.Contains(PHPUnitConfigs, value) || strings.HasSuffix(value, ":phpunit_config")
	}), "php_test")),
	"crate_features": anyOf(omittedCrateFeatures, ofKinds(anyOf(defaultCrateFeatures, featuresOfTestedCrate), rustCrateKinds...)),
	"data": anyOf(ofKinds(anyValue, "elixir_app"), ofKinds(onlyValue(GoTestData()), "go_test", "go_bench"), ofKinds(func(_ language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		return IsRustTestData(value)
	}, "rust_bench", "rust_test"), ofKinds(func(_ language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		return IsOptionalGlob(value)
	}, "swift_test"), func(_ language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		return SameExpr(value, rule.ExprFromValue([]string{ManifestName("julia")}))
	}),
	"dep_group": ofKinds(textValue(func(args language.GenerateArgs, _ *rule.Rule, group string) bool {
		return !GonePythonDepGroup(args.Config, group)
	}), "python_bench", "python_binary", "python_library", "python_test"),
	"edition":       anyValue,
	"emit_warnings": ofKinds(onlyValue(true), "rust_build_script"),
	"globals":       ofKinds(onlyValue(true), "typescript_test"),
	"gpu_archs": func(args language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		return SameExpr(value, rule.ExprFromValue(CudaArchs(args.Config)))
	},
	"ignore_deprecations": ofKinds(onlyValue("6.0"), "typescript_config"),
	"isolated_typecheck":  ofKinds(onlyValue(false), typescriptKinds...),
	"main_function": textValue(func(_ language.GenerateArgs, _ *rule.Rule, value string) bool {
		return strings.HasSuffix(value, ".main")
	}),
	"module_name": anyOf(textValue(func(_ language.GenerateArgs, r *rule.Rule, value string) bool {
		module := func(name string) string { return strings.Trim(notIdentifier.ReplaceAllString(name, "_"), "_") }
		return module(value) == module(r.Name())
	}), ofKinds(anyValue, "ocaml_library")),
	"node_modules": anyOf(onlyValue(RootNodeModules), vitestSuffix("node_modules")),
	"node_options": onlyValue([]string{"--experimental-vm-modules"}),
	"package_name": anyOf(ofKinds(anyValue, "dart_package_metadata"), ofKinds(anyValue, swiftKinds...)),
	"package_json": anyOf(onlyValue(RootPackageJSON), vitestSuffix("package_json")),
	"pkg_name":     ofKinds(anyValue, "rust_build_script"),
	pluginsAttr: ofKinds(func(args language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		return onlyProcessorPlugins(args.Config, args.Rel, value)
	}, "java_library", "java_test", "kotlin_library", "kotlin_test"),
	"platforms":    anyOf(onlyValue([]string{"android"}), ofKinds(onlyValue([]string{"ios_sim_arm64"}), "apple_ios_app")),
	"rego_version": ofKinds(onlyValue(0), "rego_library", "rego_test"),
	"resources": ofKinds(func(_ language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		return IsOptionalGlob(value)
	}, swiftKinds...),
	"target_compatible_with": ofKinds(func(_ language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		return IsPlatformSelect(value)
	}, swiftKinds...),
	runnerAttr: anyOf(onlyValue("plain"), ofKinds(anyOf(onlyValue(nodeRunner), onlyValue(vitestRunner)), "javascript_test", "typescript_test"), ofKinds(onlyValue(junitPlatform), "java_test", "kotlin_test", "scala_test"), ofKinds(textValue(func(_ language.GenerateArgs, _ *rule.Rule, value string) bool {
		_, dotnet := runnerPackages[value]
		return dotnet || value == sbtRunnerName
	}), "csharp_test", "fsharp_test", "java_test", "kotlin_test", "scala_test")),
	"preserve_jsx": ofKinds(onlyValue(true), "typescript_library", "typescript_test", "typescript_binary"),
	"rustc_env":    ofKinds(cargoPackageEnv, rustCrateKinds...),
	"size":         onlyValue("small"),
	testClassAttr: textValue(func(args language.GenerateArgs, r *rule.Rule, value string) bool {
		class := value[strings.LastIndex(value, ".")+1:]
		return slices.ContainsFunc(ruleSources(args.File, r), func(src string) bool {
			return ClassIdentity(path.Base(src), []string{path.Ext(src)}) == class
		})
	}),
	"tool":                  onlyValue("ruff"),
	"use_cc_toolchain":      ofKinds(onlyValue(1), "rust_build_script"),
	"use_default_shell_env": ofKinds(onlyValue(0), "rust_build_script"),
	"use_libtest_harness":   onlyValue(false),
	"version":               anyOf(onlyValue("1.0"), ofKinds(anyValue, "msix_package"), ofKinds(anyValue, rustCrateKinds...)),
	"visibility": anyOf(onlyValue([]string{"//visibility:public"}), ofKinds(func(args language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		return SameExpr(value, rule.ExprFromValue([]string{"//" + args.Rel + ":__subpackages__"}))
	}, "dx_tool_config")),
	junitDepsAttr: ofKinds(func(args language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
		rest := withoutRuntimeLabels(args.Config, args.Rel, value)
		if list, literal := rest.(*build.ListExpr); literal && len(list.List) == 0 {
			return true
		}
		return slices.ContainsFunc([][]string{jupiterPackages, kotestPackages, slices.Concat(kotestPackages, jupiterPackages)}, func(packages []string) bool {
			return SameExpr(rest, rule.ExprFromValue(junitPlatformLabels(args.Config, packages)))
		})
	}, "java_test", "kotlin_test"),
}

func init() {
	JudgeWrittenAttr(runtimeDepsAttr, jvmLibraryKinds, generatedRuntimeDeps)
	writtenAttrs[StripImportPrefixAttr] = textValue(func(args language.GenerateArgs, _ *rule.Rule, value string) bool {
		root, rooted := strings.CutPrefix(value, "/")
		return rooted && (root == "" || args.Rel == root || strings.HasPrefix(args.Rel, root+"/"))
	})
}

const CargoManifestDirEnv = "CARGO_MANIFEST_DIR"

func CargoManifestDir(pkg string) string { return path.Join("$${pwd}", pkg) }

func CargoManifestPath(pkg string) string { return path.Join(".", pkg) }

func cargoPackageEnv(args language.GenerateArgs, _ *rule.Rule, value build.Expr) bool {
	env, ok := value.(*build.DictExpr)
	return ok && !slices.ContainsFunc(env.List, func(kv *build.KeyValueExpr) bool {
		key, text := kv.Key.(*build.StringExpr)
		if text && key.Value == CargoManifestDirEnv {
			dir, plain := kv.Value.(*build.StringExpr)
			return !plain || dir.Value != CargoManifestDir(args.Rel) && dir.Value != CargoManifestPath(args.Rel)
		}
		return !text || key.Value != "CARGO_PKG_NAME" && key.Value != "CARGO_PKG_DESCRIPTION"
	})
}

func RegisterWrittenAttr(attr string, kinds []string, written func(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool) {
	writtenAttrs[attr] = ofKinds(written, kinds...)
}

var judgedKinds = map[string][]string{}

func JudgeWrittenAttr(attr string, kinds []string, written func(args language.GenerateArgs, r *rule.Rule, value build.Expr) bool) {
	judgedKinds[attr] = kinds
	writtenAttrs[attr] = written
}

func writtenCheck(attr, kind string) attrCheck {
	if kinds := judgedKinds[attr]; kinds != nil && !slices.Contains(kinds, kind) {
		return nil
	}
	return writtenAttrs[attr]
}

var swiftKinds = []string{"swift_binary", "swift_library", "swift_test"}

var typescriptKinds = []string{"typescript_library", "typescript_binary", "typescript_test"}

var omittedDefaults = map[string]attrCheck{
	"crate_features": omittedCrateFeatures,
	"emit_warnings":  writtenAttrs["emit_warnings"],
	"node_modules":   ofKinds(onlyValue(RootNodeModules), "javascript_test", "typescript_test"),
	"package_json":   ofKinds(onlyValue(RootPackageJSON), "javascript_test", "typescript_test"),
	"size":           writtenAttrs["size"],
	"tsconfig":       ofKinds(onlyValue(RootTSConfig), typescriptKinds...),
}

func OmittedDefault(r *rule.Rule, attr string) bool {
	isDefault := omittedDefaults[attr]
	return isDefault != nil && !KeptAttr(r, attr) && isDefault(language.GenerateArgs{}, r, r.Attr(attr))
}

func (e *Entries) editedAttrs(r *rule.Rule, generated func(attr string, value build.Expr) bool) bool {
	return Commented(e.args.File, r) || slices.ContainsFunc(r.AttrKeys(), func(attr string) bool { return e.editedAttr(r, attr, generated) })
}

func (e *Entries) editedAttr(r *rule.Rule, attr string, generated func(attr string, value build.Expr) bool) bool {
	if KeptAttr(r, attr) {
		return true
	}
	if check := binaryAttrs[attr]; check != nil {
		return !check(e.args, r, r.Attr(attr))
	}
	if attr == "data" && slices.Contains(importedDataKinds, r.Kind()) {
		return !listsImports(r.Attr(attr))
	}
	_, text := r.Attr(attr).(*build.StringExpr)
	if e.kinds[r.Kind()].MergeableAttrs[attr] && (!text || generated == nil || writtenCheck(attr, r.Kind()) == nil) {
		return false
	}
	return generated == nil || !e.kinds[r.Kind()].ResolveAttrs[attr] && !generated(attr, r.Attr(attr))
}

func (e *Entries) written(r *rule.Rule) func(attr string, value build.Expr) bool {
	return func(attr string, value build.Expr) bool {
		check := writtenCheck(attr, r.Kind())
		return GeneratedAndroidAttr(attr, value) || check != nil && check(e.args, r, value)
	}
}

func (e *Entries) EditedAttrs(r *rule.Rule) []string {
	return slices.DeleteFunc(r.AttrKeys(), func(attr string) bool { return !e.editedAttr(r, attr, e.written(r)) })
}

func (e *Entries) Unedited(r *rule.Rule) bool { return !e.editedAttrs(r, e.written(r)) }

func (e *Entries) EditedProgram(r *rule.Rule) bool { return e.editedAttrs(r, nil) }

func programFiles(file *rule.File, r *rule.Rule) []string {
	main := r.Attr("main")
	if main == nil {
		return ExprSources(file, r.Attr("srcs"))
	}
	if _, literal := main.(*build.StringExpr); !literal {
		return nil
	}
	return ExprSources(file, main)
}

func (e *Entries) goneMains(r *rule.Rule, made func(name string) bool) []string {
	files := programFiles(e.args.File, r)
	for i, file := range files {
		name, local := LocalSource(e.args.Rel, file)
		if !local || !e.Gone(name) || made(name) {
			return nil
		}
		files[i] = name
	}
	return files
}

func LostProgram(args language.GenerateArgs, kinds map[string]rule.KindInfo) func(*rule.Rule) bool {
	entries := NewEntries(args, kinds)
	compiled := func(name string) bool { return compiledHere(args, name) }
	return func(r *rule.Rule) bool { return len(entries.goneMains(r, compiled)) > 0 && !entries.writtenByHand(r) }
}

func (e *Entries) writtenByHand(r *rule.Rule) bool {
	return e.namesLabel(e.ownSources(r)) || !e.Unedited(r)
}

func (e *Entries) outlivesSources(r *rule.Rule) bool {
	return !HasSourceOnDisk(e.args, r) && e.writtenByHand(r)
}

func (e *Entries) ownSources(r *rule.Rule) []string {
	files := ruleSources(e.args.File, r)
	if len(ExprSources(e.args.File, r.Attr("srcs"))) == 0 {
		return files
	}
	runner := r.AttrString("main")
	if runner == "" || CanonicalLabel(e.from(), runner).Repo == "" {
		return files
	}
	return slices.DeleteFunc(files, func(file string) bool { return file == runner })
}

func (e *Entries) namesLabel(srcs []string) bool {
	return slices.ContainsFunc(srcs, func(src string) bool {
		name, local := LocalSource(e.args.Rel, src)
		return !local || name != src
	})
}

func (e *Entries) AllGone(r *rule.Rule, attrs []string, isEntry func(file string) bool) bool {
	found := false
	for _, attr := range attrs {
		for _, src := range ExprSources(e.args.File, r.Attr(attr)) {
			if name, _ := e.localName(src); !isEntry(name) {
				continue
			}
			if !e.Gone(src) {
				return false
			}
			found = true
		}
	}
	return found
}

func LostRule(args language.GenerateArgs, kinds map[string]rule.KindInfo, isEntry func(file string) bool, couldWrite func(r *rule.Rule, files []string) bool) func(*rule.Rule) bool {
	entries := NewEntries(args, kinds)
	return func(r *rule.Rule) bool {
		files := entries.ownSources(r)
		return !entries.namesLabel(files) && entries.AllGone(r, sourceAttrs, isEntry) && entries.Unedited(r) && couldWrite(r, files)
	}
}

func LostPackageBinary(args language.GenerateArgs, kinds map[string]rule.KindInfo, kind string, isSource func(file string) bool, targetName func() (string, error)) func(*rule.Rule) bool {
	return LostRule(args, kinds, isSource, func(r *rule.Rule, files []string) bool {
		if r.Kind() != kind || !AllMatch(files, isSource) {
			return false
		}
		name, err := targetName()
		return err == nil && r.Name() == name
	})
}

func AllMatch(files []string, match func(file string) bool) bool {
	return !slices.ContainsFunc(files, func(file string) bool { return !match(file) })
}

func (e *Entries) editedBinary(r *rule.Rule, target string) bool {
	if e.editedAttrs(r, nil) {
		return true
	}
	if r.Attr("srcs") != nil {
		return false
	}
	return slices.ContainsFunc([]string{"data", "deps"}, func(attr string) bool {
		list, literal := r.Attr(attr).(*build.ListExpr)
		return r.Attr(attr) != nil && !literal || literal && slices.ContainsFunc(list.List, func(item build.Expr) bool {
			value, quoted := item.(*build.StringExpr)
			if !quoted || rule.ShouldKeep(item) {
				return true
			}
			name, local := e.localName(value.Value)
			return !local || name != target && !e.withoutSources(name)
		})
	})
}

func (e *Entries) withoutSources(name string) bool {
	r := e.index().rules[name]
	if r == nil {
		return e.Gone(name)
	}
	_, managed := e.kinds[r.Kind()]
	return managed && OwnsByName(e.args, "")(r)
}

func (e *Entries) brokenLibrary(r *rule.Rule, kind, name string) bool {
	return r.Kind() == kind && r.Name() == name && slices.ContainsFunc(ruleSources(e.args.File, r), e.Gone)
}

func ConsumesGenerated(args language.GenerateArgs) func(*rule.Rule) bool {
	entries := NewEntries(args, nil)
	return func(r *rule.Rule) bool { return slices.ContainsFunc(entries.ownSources(r), entries.generated) }
}

func consumesUndeclared(args language.GenerateArgs, kinds map[string]rule.KindInfo) func(*rule.Rule) bool {
	entries := NewEntries(args, kinds)
	return func(r *rule.Rule) bool {
		return slices.ContainsFunc(ruleSources(args.File, r), func(src string) bool {
			return entries.classify(src) == MissingEntry && !entries.Gone(src)
		})
	}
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
	entries := NewEntries(args, kinds)
	for r, old := range regenerated(args.File, gen) {
		for _, attr := range []string{"srcs", "hdrs"} {
			list, ok := r.Attr(attr).(*build.ListExpr)
			if r.Attr(attr) == nil {
				list, ok = &build.ListExpr{}, true
			}
			if !ok {
				continue
			}
			listed := make(map[string]bool, len(list.List))
			for _, src := range r.AttrStrings(attr) {
				name, _ := LocalSource(args.Rel, src)
				listed[name] = true
			}
			for _, src := range ExprSources(args.File, old.Attr(attr)) {
				if name, _ := LocalSource(args.Rel, src); !listed[name] && entries.generated(src) && !gonePackageMember(args, r, src) {
					listed[name] = true
					list.List = append(list.List, &build.StringExpr{Value: src})
				}
			}
			if r.Attr(attr) == nil && len(list.List) > 0 {
				r.SetAttr(attr, list)
			}
		}
	}
}
