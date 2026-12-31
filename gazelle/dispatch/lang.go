package dispatch

import (
	"context"
	"flag"
	"fmt"
	"io"
	"log"
	"maps"
	"os"
	"slices"
	"sort"
	"strings"
	"sync"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const languageName = "dx_dispatch"

func composedLanguages() []language.Language { return common.RegisteredLanguages() }

func unionApparentLoads(moduleToApparentName func(string) string) []rule.LoadInfo {
	return unionApparentLoadsFrom(composedLanguages(), moduleToApparentName)
}

func unionApparentLoadsFrom(langs []language.Language, moduleToApparentName func(string) string) []rule.LoadInfo {
	var loads []rule.LoadInfo
	for _, lang := range langs {
		loads = append(loads, common.MustAs[language.ModuleAwareLanguage](lang).ApparentLoads(moduleToApparentName)...)
	}
	return loads
}

func ignoreLanguageNames(langs []language.Language) []string {
	seen := map[string]bool{}
	var names []string
	for _, lang := range langs {
		for _, key := range lang.KnownDirectives() {
			if key == "dx_ignore_import" && !seen[lang.Name()] {
				seen[lang.Name()] = true
				names = append(names, lang.Name())
			}
		}
	}
	sort.Strings(names)
	return names
}

var ignoreLanguages = sync.OnceValue(func() []string { return ignoreLanguageNames(composedLanguages()) })

var knownDirectives = sync.OnceValue(func() map[string]bool {
	known := map[string]bool{common.FixtureTestonlyDirective: true}
	for _, lang := range composedLanguages() {
		for _, key := range lang.KnownDirectives() {
			known[key] = true
		}
	}
	return known
})

type finishingLanguage interface {
	language.Language
	common.PackageFinisher
}

var finishingLanguages = sync.OnceValue(func() []finishingLanguage {
	var finishing []finishingLanguage
	for _, lang := range composedLanguages() {
		if f, ok := lang.(finishingLanguage); ok {
			finishing = append(finishing, f)
		}
	}
	return finishing
})

type dispatchLang struct {
	language.BaseLang
	errors   []common.GenerationError
	manifest *common.ManifestRecorder
	configs  []*config.Config
	snapshot common.BuildSnapshot
	deleted  []func()
	packages common.ManifestRecorder
	updated  []string
	filter   Filter
}

type Filter func(updated []string, errs []common.GenerationError) []common.GenerationError

func NewLanguage() language.Language { return &dispatchLang{} }

func NewFilteredLanguage(filter Filter) language.Language {
	return &dispatchLang{filter: filter}
}

var (
	exitProcess           = os.Exit
	stderr      io.Writer = os.Stderr
)

func (l *dispatchLang) Before(context.Context) {
	l.errors = nil
	common.Errors.Reset()
	common.TakeNamesTaken()
	common.TakeMissingMains()
	common.TakeLostDeps()
	common.TakeDepNotices()
	common.TakeSkippedFiles()
	common.TakeUncheckedFiles()
	l.deleted = nil
	l.updated = nil
	l.snapshot.Reset()
	l.configs = nil
	l.manifest = nil
	if rec, err := common.LoadManifestRecorder("dispatch"); err != nil {
		l.fail(common.UnknownPackage, "%v", err)
	} else {
		l.manifest = rec
	}
	if l.manifest != nil {
		l.manifest.IncludeOtherGen = true
		l.manifest.ApparentLoads = unionApparentLoads
	}
	l.packages = common.ManifestRecorder{IncludeOtherGen: true, ApparentLoads: unionApparentLoads}
}

func (*dispatchLang) DoneGeneratingRules() {}

func (l *dispatchLang) RegisterFlags(*flag.FlagSet, string, *config.Config) {}

func (l *dispatchLang) CheckFlags(_ *flag.FlagSet, c *config.Config) error {
	common.CacheDirs(c)
	return nil
}

func (*dispatchLang) MergedIntoParent(repoRoot, rel string) bool {
	return common.ServedFolder(repoRoot, rel)
}

func (*dispatchLang) KnownDirectives() []string { return []string{common.FixtureTestonlyDirective} }

const skippedKey = "dx_git_ignored"

type skippedFolder struct{ langs []string }

func skipGitIgnored(c *config.Config, rel string, f *rule.File, fail common.FailFunc) {
	skipped, inside := c.Exts[skippedKey].(skippedFolder)
	if f == nil {
		if !inside && common.GitIgnoredFolder(c, rel, languageName, fail) {
			c.Exts[skippedKey] = skippedFolder{c.Langs}
			c.Langs = []string{languageName}
		}
		return
	}
	if !inside {
		return
	}
	delete(c.Exts, skippedKey)
	if !slices.ContainsFunc(f.Directives, func(d rule.Directive) bool { return d.Key == "lang" }) {
		c.Langs = skipped.langs
	}
}

func (l *dispatchLang) Configure(c *config.Config, rel string, f *rule.File) {
	if c != nil {
		skipGitIgnored(c, rel, f, l.fail)
		if f != nil {
			common.FollowMappedMacros(c, f)
		}
	}
	l.trackDirectives(c, rel, f)
	if l.manifest != nil && rel == "" {
		common.SetRunScope(c, func(dir string) bool { return l.manifest.ScopeIndex(dir) >= 0 })
	}
	if f == nil {
		return
	}
	if c != nil && len(c.Langs) > 0 && !slices.Contains(c.Langs, languageName) {
		for _, d := range f.Directives {
			if d.Key == "lang" {
				l.fail(common.InPackage(rel), "lang: //%s: # gazelle:lang %s drops %s; add %s to the list", rel, strings.Join(c.Langs, ","), languageName, languageName)
				break
			}
		}
	}
	for _, d := range f.Directives {
		if d.Key != common.FixtureTestonlyDirective {
			continue
		}
		on, err := common.ParseBoolDirective(d.Value)
		if err != nil {
			l.fail(common.InPackage(rel), "%s: //%s: %v", common.FixtureTestonlyDirective, rel, err)
			continue
		}
		if c != nil {
			common.SetFixtureTestonly(c, on)
		}
	}
	declared := knownDirectives()
	for _, d := range f.Directives {
		if strings.HasPrefix(d.Key, "dx_") && !declared[d.Key] {
			l.fail(common.InPackage(rel), "%s: //%s: unknown directive # gazelle:%s", d.Key, rel, d.Key)
		}
	}
	known := ignoreLanguages()
	for _, d := range f.Directives {
		if d.Key != "dx_ignore_import" {
			continue
		}
		fields := strings.Fields(d.Value)
		if len(fields) != 2 {
			l.fail(common.InPackage(rel), "dx_ignore_import: //%s: malformed # gazelle:dx_ignore_import %s; want <language> <import>", rel, d.Value)
			continue
		}
		if !slices.Contains(known, fields[0]) {
			l.fail(common.InPackage(rel), "dx_ignore_import: //%s: unknown language %q in # gazelle:dx_ignore_import %s; use one of: %s", rel, fields[0], d.Value, strings.Join(known, ", "))
		}
	}
}

var languageNames = sync.OnceValue(func() map[string]bool {
	names := map[string]bool{}
	for _, lang := range composedLanguages() {
		names[lang.Name()] = true
	}
	return names
})

var composedKinds = sync.OnceValue(func() map[string]rule.KindInfo {
	kinds := map[string]rule.KindInfo{}
	for _, lang := range composedLanguages() {
		maps.Copy(kinds, lang.Kinds())
	}
	return kinds
})

func managedLanguages(c *config.Config, f *rule.File) map[string]bool {
	kinds := common.ManagedKinds(c, f)
	managed := map[string]bool{}
	if len(kinds) == 0 {
		return managed
	}
	for _, lang := range composedLanguages() {
		for kind := range lang.Kinds() {
			if kinds[kind] {
				managed[lang.Name()] = true
				break
			}
		}
	}
	return managed
}

func (l *dispatchLang) trackDirectives(c *config.Config, rel string, f *rule.File) {
	if l.manifest == nil || !l.manifest.WholeRepo() {
		return
	}
	own, visible := common.TrackDirectives(c, rel, f)
	for _, line := range own {
		if slices.ContainsFunc(line.Langs, func(lang string) bool { return !languageNames()[lang] }) {
			line.MarkUsed()
		}
	}
	l.manifest.Directives = append(l.manifest.Directives, own...)
	managed := managedLanguages(c, f)
	for line := range visible {
		if slices.ContainsFunc(line.Langs, func(lang string) bool { return managed[lang] }) {
			line.AffectsTargets = true
		}
	}
	if len(c.Langs) == 0 {
		return
	}
	for line := range visible {
		if slices.ContainsFunc(line.Langs, func(lang string) bool { return !slices.Contains(c.Langs, lang) }) {
			line.MarkUsed()
		}
	}
}

func (l *dispatchLang) fail(pkg common.PackageRef, format string, args ...any) {
	l.errors = append(l.errors, common.GenerationError{Language: languageName, Package: pkg, Message: fmt.Sprintf(format, args...)})
}

func (l *dispatchLang) collectUsedIgnores() []common.IgnoredImport {
	var out []common.IgnoredImport
	seen := map[[3]string]int{}
	emit := func(items []common.IgnoredImport) {
		for _, item := range items {
			key := [3]string{item.Path, item.Language, item.Value}
			if at, ok := seen[key]; ok {
				for _, rel := range item.UsedBy {
					if !slices.Contains(out[at].UsedBy, rel) {
						out[at].UsedBy = append(out[at].UsedBy, rel)
					}
				}
				sort.Strings(out[at].UsedBy)
				continue
			}
			seen[key] = len(out)
			out = append(out, item)
		}
	}
	for _, cfg := range l.configs {
		if cfg == nil {
			continue
		}
		for _, name := range ignoreLanguages() {
			emit(common.UsedIgnores(cfg, name))
		}
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Path != out[j].Path {
			return out[i].Path < out[j].Path
		}
		if out[i].Language != out[j].Language {
			return out[i].Language < out[j].Language
		}
		if out[i].Value != out[j].Value {
			return out[i].Value < out[j].Value
		}
		return strings.Join(out[i].UsedBy, "\x00") < strings.Join(out[j].UsedBy, "\x00")
	})
	return out
}

func (l *dispatchLang) AfterResolvingDeps(context.Context) {
	l.packages.CheckMacroLoads(languageName, l.fail)
	common.Errors.Add(l.errors...)
	if l.filter != nil {
		common.Errors.Add(l.filter(l.updated, common.Errors.Drain())...)
	}
	all := common.Errors.Take()
	list := os.Getenv(common.EnvListUnresolved)
	reportsAgain := list == common.ListUnresolvedNextRun
	if list != "" && !reportsAgain && common.NoticeUnplacedImports(all) {
		all = nil
	}
	if len(all) == 0 {
		for _, noticeLostDeps := range l.deleted {
			noticeLostDeps()
		}
	}
	if len(all) == 0 && l.manifest != nil {
		if err := l.manifest.Emit(l.collectUsedIgnores()); err != nil {
			common.Errors.Add(common.GenerationError{Language: languageName, Package: common.UnknownPackage, Message: err.Error()})
			all = common.Errors.Take()
		}
	}
	if len(all) > 0 {
		if err := l.snapshot.Restore(); err != nil {
			all = append(all, common.GenerationError{Language: languageName, Message: err.Error()})
		}
		if l.manifest != nil {
			if err := l.manifest.EmitFailed(all); err != nil {
				all = append(all, common.GenerationError{Language: languageName, Message: err.Error()})
			} else if reportsAgain {
				exitProcess(1)
				return
			}
		}
		printTaken(common.TakeNamesOfMappedMacros())
		reportFailure(common.SortErrors(all))
		return
	}
	if l.manifest == nil {
		printTaken(common.TakeNamesTaken())
		for _, notice := range slices.Concat(common.TakeMissingMains(), common.TakeLostDeps(), common.TakeDepNotices(), common.TakeSkippedFiles()) {
			log.New(stderr, "", 0).Print(notice.Message)
		}
		for _, file := range common.TakeUncheckedFiles() {
			log.New(stderr, "", 0).Print(file.Message())
		}
	}
}

func printTaken(names []common.NameTakenNotice) {
	for _, taken := range names {
		log.New(stderr, "", 0).Print(taken.Message)
	}
}

func reportFailure(all []common.GenerationError) {
	log.New(stderr, "", 0).Print("Generation failed:\n" + strings.Join(common.Report(all), "\n"))
	exitProcess(1)
}

func (*dispatchLang) Name() string { return languageName }

func (*dispatchLang) Kinds() map[string]rule.KindInfo { return nil }

func (l *dispatchLang) GenerateRules(args language.GenerateArgs) language.GenerateResult {
	if args.Config != nil {
		if _, skipped := args.Config.Exts[skippedKey]; skipped {
			return language.GenerateResult{}
		}
	}
	l.updated = append(l.updated, args.Rel)
	if args.Config != nil {
		l.configs = append(l.configs, args.Config)
	}
	checkAndroid(args, l.fail)
	result := l.finishPackage(args)
	checkRemoved(args, result.Empty, l.fail)
	common.MarkRemoved(args, composedKinds(), slices.Concat(args.OtherEmpty, result.Empty), slices.Concat(args.OtherGen, result.Gen))
	if args.Config != nil {
		common.HoldDepsOfBrokenSources(args, slices.Concat(args.OtherGen, result.Gen))
		if err := l.snapshot.RecordDir(args.Dir, args.Config.ValidBuildFileNames); err != nil {
			l.fail(common.InPackage(args.Rel), "%v", err)
		}
	}
	l.packages.Record(args, result)
	if l.manifest != nil {
		l.manifest.Record(args, result)
	}
	return result
}

func (l *dispatchLang) finishPackage(args language.GenerateArgs) language.GenerateResult {
	var result language.GenerateResult
	if args.Config == nil {
		return result
	}
	for _, lang := range finishingLanguages() {
		if len(args.Config.Langs) > 0 && !slices.Contains(args.Config.Langs, lang.Name()) {
			continue
		}
		finished, errs := lang.FinishPackage(args)
		for _, err := range errs {
			err.Generating = common.InPackage(args.Rel)
			l.errors = append(l.errors, err)
		}
		result.Gen = append(result.Gen, finished.Gen...)
		result.Imports = append(result.Imports, finished.Imports...)
		result.Empty = append(result.Empty, finished.Empty...)
		args.OtherGen = slices.Concat(args.OtherGen, finished.Gen)
		args.OtherEmpty = slices.Concat(args.OtherEmpty, finished.Empty)
	}
	common.NoticeMissingMains(args)
	common.NoticeExcludedOnly(args)
	common.NoticeUncheckedFiles(args)
	l.deleted = append(l.deleted, common.DeletedPrograms(args))
	if len(args.OtherGen) > 0 {
		common.MarkPackage(args.Config, args.Rel)
	}
	return result
}

func checkRemoved(args language.GenerateArgs, finished []*rule.Rule, fail common.FailFunc) {
	if args.File == nil {
		return
	}
	kinds := make(map[string]rule.KindInfo)
	removed := make(map[string]bool)
	for _, r := range slices.Concat(args.OtherEmpty, finished) {
		kinds[r.Kind()] = rule.KindInfo{}
		removed[r.Kind()+"\x00"+r.Name()] = true
	}
	defer common.OriginalKinds(args, kinds)()
	for _, r := range args.File.Rules {
		if !removed[r.Kind()+"\x00"+r.Name()] || r.ShouldKeep() {
			continue
		}
		for _, src := range common.BrokenSourceLinks(args, r) {
			fail(common.InPackage(args.Rel), "%s: //%s:%s lists %s, a link that leads to no file; repair the link, or delete it with the rule", languageName, args.Rel, r.Name(), src)
		}
	}
}
