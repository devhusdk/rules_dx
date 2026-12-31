package ownership

import (
	"bytes"
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"math"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const languageName = "ownership"

const (
	appimageKind    = "appimage_package"
	appimageSuffix  = "_appimage"
	appimageVersion = "1.0"
)

var appimageNotices = []string{"COPYING", "LICENSE", "LICENSE.md", "LICENSE.txt", "NOTICE", "NOTICE.md", "NOTICE.txt"}

const (
	msixKind     = "msix_package"
	msixSuffix   = "_msix"
	msixManifest = "Package.appxmanifest"
)

type family struct {
	kind           string
	target         string
	defs           string
	isSource       func(name string) bool
	isCertain      func(name string) bool
	sniff          func(head []byte) bool
	sniffAll       bool
	schemas        bool
	besideUpstream bool
	leavesOut      func(c *config.Config, dir string) bool
	depsByHand     bool
	loadsData      bool
	references     referencesFunc
	collect        func(args language.GenerateArgs, rep common.Reporter) (srcs, subcharts []string)
	isTest         func(name string) bool
	plan           func(args language.GenerateArgs, r *rule.Rule, files []common.SourceFile)
	resolved       []string
	config         string
	follows        func(args language.GenerateArgs, r *rule.Rule, rep common.Reporter)
}

const sniffBytes = 4096

const testDir = "tests"

var (
	cfnTemplate   = regexp.MustCompile(`(?m)^(?:AWSTemplateFormatVersion|Resources):`)
	apiSpecRoot   = regexp.MustCompile(`(?m)^(?:openapi|asyncapi|swagger):[ \t]+[^ \t\r\n#{\[]`)
	k8sAPIVersion = regexp.MustCompile(`(?m)^apiVersion:`)
	k8sKind       = regexp.MustCompile(`(?m)^kind:`)
)

const cmakeKind = "cmake_library"

var dedicatedFamilies = []family{
	{kind: "dockerfile_library", target: "dockerfile", defs: "dockerfile:defs.bzl", isSource: isDockerfile},
	{kind: cmakeKind, target: "cmake", defs: "cmake:defs.bzl", isSource: isCMake},
	{kind: "bicep_library", target: "bicep", defs: "bicep:defs.bzl", isSource: isBicep, references: bicepReferences, plan: planBicep, loadsData: true},
	{kind: asciidocKind, target: asciidocName, defs: "asciidoc:defs.bzl", isSource: isAsciiDoc},
	{kind: "cloudformation_library", target: "cloudformation", defs: "cloudformation:defs.bzl", isSource: isCloudFormationYAMLName, sniff: isCloudFormation},
	{kind: "cloudformation_library", target: "cloudformation_json", defs: "cloudformation:defs.bzl", isSource: isCloudFormationJSONName, sniff: isCloudFormationJSON, sniffAll: true},
	{kind: rstKind, target: rstName, defs: "rst:defs.bzl", isSource: isRst},
	{kind: "sql_library", target: "sql", defs: "sql:defs.bzl", isSource: isSQL},
	{kind: "make_library", target: "make", defs: "make:defs.bzl", isSource: isMake},
	{kind: terraformKind, target: terraformEcosystem, defs: "terraform:defs.bzl", isSource: isTerraform, references: terraformReferences, plan: planProviders, resolved: []string{terraformProvidersAttr}, isTest: isTerraformTest},
	{kind: "kubernetes_library", target: "kubernetes", defs: "kubernetes:defs.bzl", isSource: isYAML, sniff: isKubernetes},
	{kind: "api_spec_library", target: "api_spec", defs: "api_spec:defs.bzl", isSource: isAPISpecName, sniff: isAPISpec, sniffAll: true, follows: planAPISpec},
	{kind: helmKind, target: helmTarget, defs: "helm:defs.bzl", isSource: isHelmChart, collect: chartFiles},
}

//go:embed source_extensions.json
var sourceExtensionsJSON []byte

var sourceExtensions = func() (declared struct {
	Languages           map[string][]string `json:"languages"`
	HTMLTemplateEngines []string            `json:"html_template_engines"`
	Leftovers           map[string]nameList `json:"leftovers"`
	ListsFindings       []string            `json:"lists_findings"`
},
) {
	if err := json.Unmarshal(sourceExtensionsJSON, &declared); err != nil {
		panic(err)
	}
	return declared
}()

var families = slices.Concat(dedicatedFamilies, sourceFamilies())

func sourceFamilies() []family {
	references := map[string]referencesFunc{"pkl": pklReferences}
	var out []family
	for _, language := range slices.Sorted(maps.Keys(sourceExtensions.Languages)) {
		kind := language + "_library"
		if !slices.ContainsFunc(leftoverFamilies, func(f family) bool { return f.kind == kind }) {
			out = append(out, family{kind: kind, target: language, defs: "core:defs.bzl", isSource: hasExtension(language), references: references[language]})
		}
	}
	return out
}

func hasExtension(language string) func(string) bool {
	return func(name string) bool {
		return !common.IsTwirlTemplate(name) && slices.ContainsFunc(sourceExtensions.Languages[language], func(extension string) bool { return strings.HasSuffix(name, "."+extension) })
	}
}

func isHTMLTemplate(name string) bool {
	for _, engine := range sourceExtensions.HTMLTemplateEngines {
		if page, ok := strings.CutSuffix(name, "."+engine); ok {
			return strings.HasSuffix(page, ".html") || strings.HasSuffix(page, ".htm")
		}
	}
	return hasExtension("html_template")(name)
}

func isDockerfile(name string) bool {
	if strings.HasSuffix(name, ".dockerignore") {
		return false
	}
	for _, stem := range []string{"Dockerfile", "Containerfile"} {
		if name == stem || (strings.HasPrefix(name, stem+".") && len(name) > len(stem)+1) {
			return true
		}
	}
	for _, suffix := range []string{".Dockerfile", ".dockerfile", ".Containerfile", ".containerfile"} {
		if strings.HasSuffix(name, suffix) && len(name) > len(suffix) {
			return true
		}
	}
	return false
}

func isCMake(name string) bool {
	return name == "CMakeLists.txt" || strings.HasSuffix(name, ".cmake")
}

func isBicep(name string) bool {
	return strings.HasSuffix(name, ".bicep") || strings.HasSuffix(name, ".bicepparam")
}

func isAsciiDoc(name string) bool {
	return strings.HasSuffix(name, ".adoc") || strings.HasSuffix(name, ".asciidoc")
}

func isRst(name string) bool {
	return strings.HasSuffix(name, ".rst") || strings.HasSuffix(name, ".rest")
}

func isSQL(name string) bool {
	return strings.HasSuffix(name, ".sql")
}

func isMake(name string) bool {
	return name == "Makefile" || name == "makefile" || name == "GNUmakefile" || strings.HasSuffix(name, ".mk")
}

func isTerraform(name string) bool {
	return strings.HasSuffix(name, ".tf")
}

func isHelmChart(name string) bool {
	return name == helmManifest
}

func isYAML(name string) bool { return hasExtension("yaml")(name) }

func isKubernetes(head []byte) bool { return k8sAPIVersion.Match(head) && k8sKind.Match(head) }

func isCloudFormationYAMLName(name string) bool {
	return isYAML(name) || path.Ext(name) == ".template"
}

func isCloudFormationJSONName(name string) bool {
	ext := path.Ext(name)
	return ext == ".json" || ext == ".template"
}

func isAPISpecName(name string) bool { return isYAML(name) || path.Ext(name) == ".json" }

func jsonText(data []byte) ([]byte, bool) {
	text := bytes.TrimSpace(bytes.TrimPrefix(data, []byte("\ufeff")))
	return text, bytes.HasPrefix(text, []byte("{"))
}

func jsonRoot(text []byte, keys ...string) map[string]json.RawMessage {
	var root map[string]json.RawMessage
	if !slices.ContainsFunc(keys, func(key string) bool { return bytes.Contains(text, []byte(`"`+key+`"`)) }) || json.Unmarshal(text, &root) != nil {
		return nil
	}
	return root
}

func isAPISpec(data []byte) bool {
	if text, isJSON := jsonText(data); isJSON {
		keys := []string{"openapi", "asyncapi", "swagger"}
		root := jsonRoot(text, keys...)
		return slices.ContainsFunc(keys, func(key string) bool { return root[key] != nil && !bytes.HasPrefix(root[key], []byte("{")) })
	}
	return apiSpecRoot.Match(data[:min(len(data), sniffBytes)])
}

func isCloudFormation(head []byte) bool { return cfnTemplate.Match(head) }

func isCloudFormationJSON(data []byte) bool {
	text, isJSON := jsonText(data)
	if !isJSON {
		return false
	}
	root := jsonRoot(text, "AWSTemplateFormatVersion", "Resources")
	if root["AWSTemplateFormatVersion"] != nil {
		return true
	}
	var resources map[string]struct{ Type string }
	if json.Unmarshal(root["Resources"], &resources) != nil {
		return false
	}
	return slices.ContainsFunc(slices.Collect(maps.Values(resources)), func(resource struct{ Type string }) bool {
		return strings.Contains(resource.Type, "::")
	})
}

func (f family) matches(name string, heads *headCache) bool {
	if !f.isSource(path.Base(name)) {
		return false
	}
	if f.sniff == nil || f.isCertain != nil && f.isCertain(path.Base(name)) {
		return true
	}
	limit := int64(sniffBytes)
	if f.sniffAll {
		limit = math.MaxInt64
	}
	head := heads.read(name, limit)
	return head.ok && f.sniff(head.data)
}

type fileHead struct {
	data []byte
	ok   bool
}

type headKey struct {
	name  string
	limit int64
}

type headCache struct {
	args   language.GenerateArgs
	rep    common.Reporter
	heads  map[headKey]fileHead
	failed map[string]bool
}

func newHeadCache(args language.GenerateArgs, rep common.Reporter) *headCache {
	return &headCache{args: args, rep: rep, heads: map[headKey]fileHead{}, failed: map[string]bool{}}
}

func (c *headCache) read(name string, limit int64) fileHead {
	key := headKey{name: name, limit: limit}
	if head, ok := c.heads[key]; ok || c.failed[name] {
		return head
	}
	head, err := readHead(filepath.Join(c.args.Dir, name), limit)
	switch {
	case err == nil:
	case listedInFamily(c.args, name):
		common.FailRead(c.rep.Fail, languageName, c.args.Rel, name, err)
	case errors.Is(err, fs.ErrNotExist) || errors.Is(err, common.ErrNotRegular):
	default:
		fmt.Fprintf(os.Stderr, "%s: %s: skipped %s: %v\n", languageName, c.args.Rel, name, err)
	}
	c.heads[key] = head
	c.failed[name] = err != nil
	return head
}

func readHead(name string, limit int64) (fileHead, error) {
	data, err := common.ReadHead(name, limit)
	return fileHead{data: data, ok: err == nil}, err
}

func listedInFamily(args language.GenerateArgs, name string) bool {
	return args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool {
		return slices.ContainsFunc(slices.Concat(families, leftoverFamilies), func(f family) bool { return f.kind == r.Kind() }) && slices.Contains(common.ListedFiles(args, r, "srcs"), name)
	})
}

func kinds() map[string]rule.KindInfo {
	out := map[string]rule.KindInfo{}
	for _, f := range slices.Concat(families, leftoverFamilies) {
		info := common.LibraryKindInfo()
		if f.schemas {
			info.ResolveAttrs["schemas"] = true
		}
		if pageTargets[f.kind] != "" {
			info.ResolveAttrs["links"] = true
		}
		if f.kind == markdownKind || f.kind == htmlKind {
			info.MergeableAttrs[builderAttr] = true
		}
		if f.collect != nil {
			info.MergeableAttrs[helmSubcharts] = true
		}
		for _, attr := range f.resolved {
			info.ResolveAttrs[attr] = true
		}
		if f.follows != nil {
			info.MergeableAttrs[apiSpecRefs], info.MergeableAttrs[apiSpecData] = true, true
		}
		if f.loadsData {
			info.MergeableAttrs["data"] = true
		}
		if f.depsByHand {
			delete(info.MergeableAttrs, "deps")
			delete(info.ResolveAttrs, "deps")
		}
		out[f.kind] = info
	}
	for _, kind := range shellProgramKinds {
		out[kind] = common.LibraryKindInfo("data")
	}
	out[appimageKind] = rule.KindInfo{
		MatchAttrs:     []string{"desktop"},
		NonEmptyAttrs:  map[string]bool{"binary": true, "desktop": true, "icon": true, "notice": true},
		MergeableAttrs: map[string]bool{"binary": true, "desktop": true, "icon": true, "notice": true},
	}
	out[msixKind] = rule.KindInfo{
		MatchAttrs:     []string{"identity_name"},
		NonEmptyAttrs:  map[string]bool{"binary": true, "identity_name": true, "logo": true, "notice": true, "publisher": true, "version": true},
		MergeableAttrs: map[string]bool{"binary": true, "display_name": true, "identity_name": true, "logo": true, "notice": true, "publisher": true, "version": true},
	}
	out[dependencySetKind] = rule.KindInfo{NonEmptyAttrs: map[string]bool{"tags": true}}
	return out
}

func generate(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	var result language.GenerateResult
	var claimants []common.Claimant
	heads := newHeadCache(args, rep)
	entries := common.NewEntries(args, kinds)
	owners := common.FileOwners(args, kinds)
	local := besideOtherTargets(args, families)
	adoptReferences(args, rep, local, nil)
	owns := func(f family, entry string) bool { return f.couldWrite(args, entry) }
	_, flutterDesktop := common.FlutterDesktopFolder(args.Config, args.Rel)
	for _, f := range local {
		if flutterDesktop && f.kind == cmakeKind {
			continue
		}
		listed := owners.Where(func(o common.Owner) bool {
			return o.LeavesOut() || o.Ours() && o.Kind == f.kind && o.Name != f.target && o.Attr == "srcs"
		})
		var srcs, subcharts []string
		if f.collect != nil && listed[helmManifest] && common.ExistingRule(args.File, f.kind, f.target) == nil {
			continue
		}
		if f.collect != nil {
			srcs, subcharts = f.collect(args, rep)
		} else {
			srcs = slices.DeleteFunc(slices.Clone(args.RegularFiles), func(name string) bool { return !f.matches(name, heads) })
		}
		if f.isTest != nil && len(srcs) > 0 {
			srcs = append(srcs, testFiles(args, f.isTest, rep)...)
		}
		srcs = slices.DeleteFunc(srcs, func(name string) bool { return listed[name] })
		r := f.rule(entries, srcs, owns)
		if r == nil {
			continue
		}
		if f.collect != nil {
			entries.SetInherited(r, helmSubcharts, nil, subcharts, func(entry string, kind common.EntryKind) bool {
				return kind == common.MissingEntry || kind == common.FileEntry && owns(f, entry)
			})
		}
		if f.follows != nil {
			f.follows(args, r, rep)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, f.imports(args, r, rep))
		claimants = append(claimants, f.claims(args.Rel, srcs)...)
	}
	if args.File == nil && len(result.Gen) > 0 {
		if owner, ok := common.AncestorOwner(args.Config, args.Rel); ok {
			common.NoticeAncestorOwned(args.Rel, owner)
			return language.GenerateResult{}
		}
	}
	sets, authoritative := dependencySets(args, rep)
	result.Gen = append(result.Gen, sets...)
	for range sets {
		result.Imports = append(result.Imports, nil)
	}
	if err := common.CheckClaims(args.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	result = common.MergeStaleOwned(args, result, kinds, func(existing *rule.Rule) bool {
		return generatedBy(local, existing) || dependencySetStale(existing, authoritative)
	})
	return dropExcluded(args, result, entries, local, func(f family, entry string) bool {
		name, _ := common.LocalSource(args.Rel, entry)
		return owns(f, entry) && common.Excluded(args.Config, path.Join(args.Rel, name))
	})
}

func besideOtherTargets(args language.GenerateArgs, families []family) []family {
	local := slices.Clone(families)
	for i, f := range local {
		renamed := f.target + "_files"
		taken := slices.ContainsFunc(args.OtherGen, func(r *rule.Rule) bool { return r.Name() == f.target && r.Kind() != f.kind })
		if taken || common.ExistingRule(args.File, f.kind, renamed) != nil {
			local[i].target = renamed
		}
	}
	return local
}

func (f family) rule(entries *common.Entries, srcs []string, owns func(f family, entry string) bool) *rule.Rule {
	sort.Strings(srcs)
	r := rule.NewRule(f.kind, f.target)
	entries.SetInherited(r, "srcs", nil, srcs, func(entry string, kind common.EntryKind) bool {
		return kind == common.MissingEntry || kind == common.FileEntry && owns(f, entry)
	})
	if r.Attr("srcs") == nil {
		return nil
	}
	if f.config != "" {
		r.SetAttr("aspect_hints", []string{":" + f.config})
	}
	return r
}

func (f family) couldWrite(args language.GenerateArgs, entry string) bool {
	name, local := common.LocalSource(args.Rel, entry)
	if f.collect != nil {
		return local
	}
	if local && f.isTest != nil && f.isTest(path.Base(name)) {
		return !strings.Contains(name, "/") || strings.HasPrefix(name, testDir+"/")
	}
	return local && !strings.Contains(name, "/") && f.isSource(name)
}

func testFiles(args language.GenerateArgs, isTest func(string) bool, rep common.Reporter) []string {
	var out []string
	for _, name := range args.RegularFiles {
		if isTest(name) {
			out = append(out, name)
		}
	}
	if !slices.Contains(args.Subdirs, testDir) {
		return out
	}
	root := path.Join(args.Rel, testDir)
	err := common.WalkDir(args.Config, root, func(name string, d fs.DirEntry, err error) error {
		switch {
		case err != nil:
			common.NoteSkipped(languageName, name, err)
		case d.IsDir() && (common.IsPackage(args.Config, name) || common.Excluded(args.Config, name) || common.GitIgnored(args.Config, name, true, languageName, rep.Fail) || holdsSource(args.Config, name, isTerraform)):
			return fs.SkipDir
		case !d.IsDir() && d.Type().IsRegular() && isTest(d.Name()) && !common.Excluded(args.Config, name) && !common.GitIgnored(args.Config, name, false, languageName, rep.Fail):
			out = append(out, strings.TrimPrefix(strings.TrimPrefix(name, args.Rel), "/"))
		}
		return nil
	})
	if err != nil {
		common.NoteSkipped(languageName, root, err)
	}
	return out
}

func (f family) claims(rel string, srcs []string) []common.Claimant {
	if len(srcs) == 0 {
		return nil
	}
	return []common.Claimant{{Name: f.target, Source: path.Join(rel, srcs[0]), Kind: f.kind}}
}

func dropExcluded(args language.GenerateArgs, result language.GenerateResult, entries *common.Entries, families []family, dropped func(f family, entry string) bool) language.GenerateResult {
	if args.File == nil {
		return result
	}
	for _, f := range families {
		existing := common.ExistingRule(args.File, f.kind, f.target)
		if existing == nil || common.ExistingRule(&rule.File{Rules: result.Gen}, f.kind, f.target) != nil || common.HasComputedSources(existing) || !entries.Unedited(existing) || entries.BuiltByMacro(existing) {
			continue
		}
		found := false
		onlyDropped := common.AllMatch(existing.AttrStrings("srcs"), func(entry string) bool {
			if dropped(f, entry) {
				found = true
				return true
			}
			return entries.Gone(entry)
		})
		if found && onlyDropped {
			result.Empty = append(result.Empty, rule.NewRule(f.kind, f.target))
		}
	}
	return result
}

func finish(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	removed := removedTargets(args)
	binary := soleBinary(args, removed)
	lost := lostFiles(args, kinds, binary)
	stale := func(existing *rule.Rule) bool {
		return !common.HasKeptAttr(existing) &&
			(appimageStale(existing, args.RegularFiles, removed) || msixStale(existing, args.RegularFiles, removed) || lost(existing))
	}
	gen := appimageRules(args, binary)
	if r := msixRule(args, binary, stale, rep); r != nil {
		gen = append(gen, r)
	}
	result := common.MergeStaleOwned(args, language.GenerateResult{Gen: gen, Imports: make([]any, len(gen))}, kinds, stale)
	entries := common.NewEntries(args, kinds)
	merged := args
	merged.OtherGen, merged.OtherEmpty = slices.Concat(args.OtherGen, result.Gen), slices.Concat(args.OtherEmpty, result.Empty)
	left := newLeftovers(merged, kinds, rep)
	adoptReferences(args, rep, shellFamilies, left.setData)
	leftovers, claimants := left.rules(entries)
	if err := common.CheckClaims(merged.File, merged.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	listed := common.MergeStaleOwned(args, language.GenerateResult{Gen: leftovers, Imports: left.imports(leftovers)}, kinds, func(existing *rule.Rule) bool {
		return left.isStaleProgram(entries, existing) || generatedBy(left.families, existing) || left.configLibraries[existing.Name()]
	})
	listed = dropExcluded(args, listed, entries, left.families, left.dropped)
	merged.OtherGen, merged.OtherEmpty = slices.Concat(merged.OtherGen, listed.Gen), slices.Concat(merged.OtherEmpty, listed.Empty)
	for _, r := range args.OtherGen {
		if r.Kind() == mdxKind || r.Name() == pageTargets[r.Kind()] && (r.Kind() == asciidocKind || r.Kind() == rstKind) {
			left.planLinks(r, r.AttrStrings("srcs"))
		}
		if slices.Contains(scriptKinds, r.Kind()) {
			left.planImports(r)
		}
	}
	listed = left.addFileGroups(merged, entries, listed)
	resources := common.FinishResourceGroup(args, common.MergedRules(merged))
	testData := common.FinishTestData(args, common.MergedRules(merged))
	return language.GenerateResult{
		Gen:     slices.Concat(result.Gen, listed.Gen, resources.Gen, testData.Gen),
		Imports: slices.Concat(result.Imports, listed.Imports, resources.Imports, testData.Imports),
		Empty:   slices.Concat(result.Empty, listed.Empty, resources.Empty, testData.Empty),
	}
}

func generatedBy(families []family, r *rule.Rule) bool {
	return slices.ContainsFunc(families, func(f family) bool { return f.kind == r.Kind() && f.target == r.Name() })
}

func removedTargets(args language.GenerateArgs) map[string]bool {
	removed := make(map[string]bool)
	for _, r := range common.RemovedRules(args) {
		removed[r.Name()] = true
	}
	for _, r := range args.OtherGen {
		delete(removed, r.Name())
	}
	return removed
}

type appxManifest struct {
	Identity struct {
		Name      string `xml:"Name,attr"`
		Publisher string `xml:"Publisher,attr"`
		Version   string `xml:"Version,attr"`
	} `xml:"Identity"`
	DisplayName string `xml:"Properties>DisplayName"`
	Logo        string `xml:"Properties>Logo"`
}

func msixRule(args language.GenerateArgs, binary string, stale func(*rule.Rule) bool, rep common.Reporter) *rule.Rule {
	if !slices.Contains(args.RegularFiles, msixManifest) {
		return nil
	}
	notices := noticeFiles(args.RegularFiles)
	if len(notices) == 0 {
		return nil
	}
	if binary == "" || handwrittenMsix(args.File, binary, stale) {
		return nil
	}
	data, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, msixManifest)
	if !ok {
		return nil
	}
	r, err := manifestMsix(data, binary, notices)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: parse %s: %v", languageName, args.Rel, msixManifest, err)
	}
	return r
}

func manifestMsix(data []byte, binary string, notices []string) (*rule.Rule, error) {
	var m appxManifest
	if err := common.NewXMLDecoder(data).Decode(&m); err != nil {
		return nil, err
	}
	logo := path.Clean(strings.ReplaceAll(m.Logo, `\`, "/"))
	if m.Identity.Name == "" || m.Identity.Publisher == "" || m.Identity.Version == "" || !strings.HasSuffix(strings.ToLower(logo), ".png") || path.IsAbs(logo) || logo == ".." || strings.HasPrefix(logo, "../") {
		return nil, nil
	}
	r := rule.NewRule(msixKind, binary+msixSuffix)
	r.SetAttr("binary", ":"+binary)
	if m.DisplayName != "" && !strings.HasPrefix(m.DisplayName, "ms-resource:") {
		r.SetAttr("display_name", m.DisplayName)
	}
	r.SetAttr("identity_name", m.Identity.Name)
	r.SetAttr("logo", logo)
	r.SetAttr("notice", notices)
	r.SetAttr("publisher", m.Identity.Publisher)
	r.SetAttr("version", m.Identity.Version)
	return r, nil
}

func handwrittenMsix(file *rule.File, binary string, stale func(*rule.Rule) bool) bool {
	if file == nil {
		return false
	}
	var names []string
	for _, r := range file.Rules {
		if r.Kind() == msixKind && !stale(r) {
			names = append(names, r.Name())
		}
	}
	return len(names) > 0 && !slices.Contains(names, binary+msixSuffix)
}

func msixStale(existing *rule.Rule, files []string, removed map[string]bool) bool {
	binary := strings.TrimPrefix(existing.AttrString("binary"), ":")
	return existing.Kind() == msixKind && existing.Name() == binary+msixSuffix && (removed[binary] || !slices.Contains(files, msixManifest))
}

func noticeFiles(files []string) []string {
	var notices []string
	for _, name := range files {
		if slices.Contains(appimageNotices, name) {
			notices = append(notices, name)
		}
	}
	sort.Strings(notices)
	return notices
}

func appimageRules(args language.GenerateArgs, binary string) []*rule.Rule {
	notices := noticeFiles(args.RegularFiles)
	if len(notices) == 0 || binary == "" {
		return nil
	}
	var out []*rule.Rule
	for _, desktop := range args.RegularFiles {
		name, ok := strings.CutSuffix(desktop, ".desktop")
		if !ok || name == "" || strings.Contains(name, "/") {
			continue
		}
		icon := appimageIcon(args.RegularFiles, name)
		if icon == "" || handwrittenAppimage(args.File, desktop) {
			continue
		}
		out = append(out, newAppimage(name, binary, icon, notices))
	}
	return out
}

func newAppimage(name, binary, icon string, notices []string) *rule.Rule {
	r := rule.NewRule(appimageKind, name+appimageSuffix)
	r.SetAttr("app_name", name)
	r.SetAttr("binary", ":"+binary)
	r.SetAttr("desktop", name+".desktop")
	r.SetAttr("icon", icon)
	r.SetAttr("notice", notices)
	r.SetAttr("version", appimageVersion)
	return r
}

func soleBinary(args language.GenerateArgs, removed map[string]bool) string {
	names := map[string]bool{}
	add := func(r *rule.Rule) {
		if strings.HasSuffix(r.Kind(), "_binary") && r.Kind() != shellBinaryKind && r.Name() != "" {
			names[r.Name()] = true
		}
	}
	if args.File != nil {
		for _, r := range args.File.Rules {
			if !removed[r.Name()] {
				add(r)
			}
		}
	}
	for _, r := range args.OtherGen {
		add(r)
	}
	if len(names) != 1 {
		return ""
	}
	for name := range names {
		return name
	}
	return ""
}

func handwrittenAppimage(file *rule.File, desktop string) bool {
	want := strings.TrimSuffix(desktop, ".desktop") + appimageSuffix
	return file != nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		return r.Kind() == appimageKind && r.Name() != want && r.AttrString("desktop") == desktop
	})
}

func appimageStale(existing *rule.Rule, files []string, removed map[string]bool) bool {
	binary := strings.TrimPrefix(existing.AttrString("binary"), ":")
	desktop := existing.AttrString("desktop")
	return existing.Kind() == appimageKind && existing.Name() == strings.TrimSuffix(desktop, ".desktop")+appimageSuffix && (removed[binary] || !slices.Contains(files, desktop))
}

func appimageIcons(name string) []string { return []string{name + ".png", name + ".svg"} }

func appimageIcon(files []string, name string) string {
	for _, icon := range appimageIcons(name) {
		if slices.Contains(files, icon) {
			return icon
		}
	}
	return ""
}

func lostFiles(args language.GenerateArgs, kinds map[string]rule.KindInfo, binary string) func(*rule.Rule) bool {
	entries, files := common.NewEntries(args, kinds), args.RegularFiles
	listed := func(string) bool { return true }
	return func(existing *rule.Rule) bool {
		notices := existing.AttrStrings("notice")
		if binary == "" || !common.AllMatch(notices, func(name string) bool { return slices.Contains(appimageNotices, name) }) {
			return false
		}
		lostNotice := len(noticeFiles(files)) == 0 && entries.AllGone(existing, []string{"notice"}, listed)
		switch existing.Kind() {
		case appimageKind:
			app, icon := existing.AttrString("app_name"), existing.AttrString("icon")
			lostIcon := appimageIcon(files, app) == "" && slices.Contains(appimageIcons(app), icon) && entries.Gone(icon)
			return (lostIcon || lostNotice && icon == appimageIcon(files, app)) && existing.Name() == app+appimageSuffix &&
				common.SameAttrs(args.File, existing, newAppimage(app, binary, icon, notices))
		case msixKind:
			if !lostNotice || existing.Name() != binary+msixSuffix {
				return false
			}
			data, err := common.ReadOptional(filepath.Join(args.Dir, msixManifest))
			if err != nil || data == nil {
				return false
			}
			want, err := manifestMsix(data, binary, notices)
			return err == nil && want != nil && common.SameAttrs(args.File, existing, want)
		}
		return false
	}
}

type ownershipLang struct {
	*common.SingleLang
}

func (l *ownershipLang) FinishPackage(args language.GenerateArgs) (language.GenerateResult, []common.GenerationError) {
	return l.Finish(args, finish)
}

func NewLanguage() language.Language {
	kindDefs := map[string]string{}
	var extra, index []string
	for _, f := range slices.Concat(families, leftoverFamilies) {
		kindDefs[f.kind] = f.defs
		extra = append(extra, f.kind)
		index = append(index, f.kind)
	}
	kindDefs[appimageKind] = "appimage:defs.bzl"
	kindDefs[msixKind] = "msix:defs.bzl"
	kindDefs[dependencySetKind] = "core:dependency_set.bzl"
	extra = append(extra, appimageKind, msixKind, dependencySetKind)
	for _, kind := range shellProgramKinds {
		kindDefs[kind] = shellFamily.defs
		extra = append(extra, kind)
	}
	return &ownershipLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    families[0].kind,
		ExtraKinds:     extra[1:],
		Kinds:          kinds(),
		DefsPackage:    families[0].defs,
		KindDefs:       kindDefs,
		IndexKinds:     index[1:],
		ImportAttr:     "srcs",
		Identity:       func(name string) string { return name },
		PathIdentity:   true,
		IsImportSource: func(string) bool { return true },
		Places:         func(string) bool { return false },
		UnresolvedHint: "add a library with that file in srcs or an exact # gazelle:resolve ownership mapping",
		Generate:       generate,
		ConfigureExt: func(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
			for _, failure := range common.ConfigureExternal(c, rel, f) {
				rep.Fail(failure.Package, "%s", failure.Message)
			}
		},
	})}
}

func init() {
	common.RegisterFolderOwner(chartOwner)
	common.RegisterLanguage(NewLanguage)
	for _, f := range leftoverFamilies {
		common.RegisterFileLibrary(f.kind, f.target)
	}
	for _, group := range fileGroups {
		common.RegisterFileLibrary(group.kind, group.name)
	}
	common.RegisterFileLibrary(fileGroupKind, common.ResourceFiles)
}
