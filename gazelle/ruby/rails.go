package ruby

import (
	"errors"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

const (
	railsLibraryName = "rails_app"
	railsServerName  = "server"
	railsTestName    = "rails_test"
	railsRootEnv     = "DX_RAILS_ROOT"
)

var railsFolders = []string{"app", "bin", "config", "db", "lib", "public", "test", "vendor"}

var railsRootFiles = []string{".ruby-version", "Gemfile.lock"}

var railsExcludes = []string{"**/.env*", "config/**/*.key", "db/**/*.sqlite3*", "vendor/bundle/**"}

func isRailsRoot(c *config.Config, rel string) bool {
	return common.IsFile(c, path.Join(rel, "config/application.rb")) && common.IsFile(c, path.Join(rel, "bin/rails"))
}

func railsOwner(c *config.Config, rel string) (string, bool) {
	for dir := range common.Parents(rel) {
		folder, _, _ := strings.Cut(strings.TrimPrefix(strings.TrimPrefix(rel, dir), "/"), "/")
		if slices.Contains(railsFolders, folder) && isRailsRoot(c, dir) {
			return "//" + dir + ":" + railsLibraryName, true
		}
	}
	return "", false
}

func isRegular(file string) bool {
	info, err := os.Stat(file)
	return err == nil && info.Mode().IsRegular()
}

type railsFiles struct {
	sources, data []string
	testSources   []string
	tests         bool
}

func readRailsFiles(dir string) (railsFiles, error) {
	var found railsFiles
	for _, name := range railsRootFiles {
		if isRegular(filepath.Join(dir, name)) {
			found.data = append(found.data, name)
		}
	}
	entries, err := os.ReadDir(dir)
	if err != nil {
		return found, err
	}
	for _, entry := range entries {
		if !entry.IsDir() && isSupported(entry.Name()) {
			found.sources = append(found.sources, entry.Name())
			found.testSources = append(found.testSources, entry.Name())
		}
	}
	for _, folder := range railsFolders {
		var files, ruby, tasks bool
		if _, statErr := os.Stat(filepath.Join(dir, folder)); errors.Is(statErr, fs.ErrNotExist) {
			continue
		}
		err = fs.WalkDir(os.DirFS(dir), folder, func(name string, entry fs.DirEntry, walkErr error) error {
			if walkErr != nil || entry.IsDir() {
				return walkErr
			}
			files = true
			ruby = ruby || common.HasExt(name, SupportedExts)
			tasks = tasks || common.HasExt(name, []string{".rake"})
			if folder != "vendor" && isSupported(name) {
				found.testSources = append(found.testSources, name)
			}
			found.tests = found.tests || folder == "test" && strings.HasSuffix(name, "_test.rb") && !strings.HasPrefix(name, "test/system/")
			return nil
		})
		if err != nil {
			return found, err
		}
		if files {
			found.data = append(found.data, folder+"/**")
		}
		if ruby && folder != "test" && folder != "vendor" {
			found.sources = append(found.sources, folder+"/**/*.rb")
		}
		if tasks && folder != "test" && folder != "vendor" {
			found.sources = append(found.sources, folder+"/**/*.rake")
		}
	}
	return found, nil
}

func isRailsGlob(value build.Expr) bool {
	glob, ok := rule.ParseGlobExpr(value)
	return ok && slices.Equal(glob.Excludes, railsExcludes) && !slices.ContainsFunc(glob.Patterns, func(pattern string) bool {
		folder, rest, nested := strings.Cut(pattern, "/")
		if !nested {
			return !isSupported(pattern) && !slices.Contains(railsRootFiles, pattern)
		}
		return !slices.Contains(railsFolders, folder) || !slices.Contains([]string{"**", "**/*.rb", "**/*.rake"}, rest)
	})
}

func generateRails(args language.GenerateArgs, rep common.Reporter) language.GenerateResult {
	repo := gemRepo(args.Config, "rails")
	if repo == "" {
		rep.Fail(common.InPackage(args.Rel), "ruby: //%s: a Rails app needs the rails gem in ruby.lock.json; add it to Gemfile", args.Rel)
		return language.GenerateResult{}
	}
	files, err := readRailsFiles(args.Dir)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "ruby: //%s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	requireRailsTestFolders(args, files.testSources, rep)
	slices.Sort(files.sources)
	slices.Sort(files.data)
	gems := "@" + repo
	root := path.Clean("./" + args.Rel)
	data := rule.GlobValue{Patterns: files.data, Excludes: railsExcludes}

	library := rule.NewRule(LibraryKind, railsLibraryName)
	var old *rule.Rule
	if args.File != nil {
		old = common.ExistingRule(args.File, LibraryKind, railsLibraryName)
	}
	common.SetOwnedAttr(library, old, "srcs", rule.ExprFromValue(rule.GlobValue{Patterns: files.sources, Excludes: railsExcludes}), isRailsGlob)
	common.SetOwnedAttr(library, old, "data", rule.ExprFromValue(data), isRailsGlob)
	library.SetAttr("deps", []string{gems})
	library.SetAttr("visibility", []string{"//visibility:public"})

	server := rule.NewRule(BinaryKind, railsServerName)
	setRailsMain(args.Config, server, "rails_server")
	server.SetAttr("env", map[string]string{railsRootEnv: root})
	server.SetAttr("deps", []string{":" + railsLibraryName, gems})

	gen := []*rule.Rule{library, server}
	if files.tests {
		test := rule.NewRule(TestKind, railsTestName)
		main := setRailsMain(args.Config, test, "rails_test_runner")
		common.NewEntries(args, rubyKinds).Set(test, "data", []string{main}, func(entry string, _ common.EntryKind) bool { return entry == main })
		test.SetAttr("env", map[string]string{railsRootEnv: root, "RAILS_ENV": "test"})
		test.SetAttr("deps", []string{":" + railsLibraryName, gems})
		gen = append(gen, test)
	}
	imports := make([]any, len(gen))
	for i := range imports {
		imports[i] = common.WrapImportSet(nil)
	}
	return language.GenerateResult{Gen: gen, Imports: imports}
}

func setRailsMain(c *config.Config, r *rule.Rule, script string) string {
	main := common.RulesDxLabel(c, "ruby", script).String()
	r.SetAttr("main", main)
	r.SetAttr("data", []string{main})
	return main
}
