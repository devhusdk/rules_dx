package cc

import (
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	mocHdrs = "moc_hdrs"
	mocSrcs = "moc_srcs"
	mocExt  = ".moc"
	forms   = "forms"
	bridges = "bridges"
)

var headerAttrs = []string{"srcs", "hdrs", mocHdrs}

var qtKinds = map[string]bool{
	QtLibraryKind: true,
	QtTestKind:    true,
	QtBinaryKind:  true,
	QtModuleKind:  true,
	QtRustKind:    true,
}

var indexOnlyKinds = map[string]rule.KindInfo{
	QtModuleKind: qtLibraryKindInfo(),
	QtRustKind: {
		NonEmptyAttrs:  map[string]bool{"srcs": true, bridges: true},
		MergeableAttrs: map[string]bool{"srcs": true, bridges: true},
		ResolveAttrs:   map[string]bool{"cc_deps": true},
	},
}

func producedHeaders(f *rule.File, r *rule.Rule) []string {
	var headers []string
	for _, form := range common.LocalSources(f, r, forms) {
		headers = append(headers, "ui_"+strings.TrimSuffix(path.Base(form), path.Ext(form))+".h")
	}
	for _, bridge := range common.LocalSources(f, r, bridges) {
		stem := strings.TrimSuffix(bridge, path.Ext(bridge))
		headers = append(headers, stem+".cxxqt.h", stem+".cxx.h")
	}
	return headers
}

func settleOwnHeaders(args language.GenerateArgs, result language.GenerateResult, rep common.Reporter) {
	parsed := lexCache{}
	for i, r := range result.Gen {
		set, ok := result.Imports[i].(common.ImportSet)
		if !ok || !qtKinds[r.Kind()] {
			continue
		}
		written := common.ExistingRule(args.File, r.Kind(), r.Name())
		if written == nil {
			written = r
		}
		own := make(map[string]bool)
		for _, header := range producedHeaders(args.File, written) {
			own[path.Join(args.Rel, header)] = true
		}
		headers, err := ownHeaders(args, written)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
			continue
		}
		names := slices.Clone(set.Names)
		for header, content := range headers {
			own[path.Join(args.Rel, header)] = true
			names = append(names, parsed.get(content).resolvableIncludes(args.Config)...)
		}
		slices.Sort(names)
		set.Names = slices.DeleteFunc(slices.Compact(names), func(name string) bool {
			return slices.ContainsFunc(IncludeKeys(args.Rel, name), func(key string) bool { return own[key] })
		})
		result.Imports[i] = set
	}
}

func ownHeaders(args language.GenerateArgs, r *rule.Rule) (map[string][]byte, error) {
	contents := make(map[string][]byte)
	for _, attr := range headerAttrs {
		for _, header := range common.LocalSources(args.File, r, attr) {
			if !IsHeader(header) {
				continue
			}
			content, err := common.ReadOptional(filepath.Join(args.Dir, filepath.FromSlash(header)))
			if err != nil {
				return nil, err
			}
			contents[header] = content
		}
	}
	return contents, nil
}

func companionMocHeaders(args language.GenerateArgs, src string, parsed lexCache) (map[string][]byte, error) {
	contents := make(map[string][]byte)
	stem := strings.TrimSuffix(src, path.Ext(src))
	for _, ext := range SupportedHdrExts {
		header := stem + ext
		if !slices.Contains(args.RegularFiles, header) || len(common.FileOwners(args, ccKinds).Of(header)) > 0 {
			continue
		}
		content, err := common.ReadSource(filepath.Join(args.Dir, header))
		if err != nil {
			return nil, err
		}
		if parsed.get(content).definesQtMeta() {
			contents[header] = content
		}
	}
	return contents, nil
}

type qtSources struct {
	tests map[string]bool
	mocs  map[string]string
	mains map[string]bool
}

func findQtSources(args language.GenerateArgs, parsed lexCache) (qtSources, error) {
	found := qtSources{tests: map[string]bool{}, mocs: map[string]string{}, mains: map[string]bool{}}
	programs := programSources(args)
	needsMain := false
	for _, src := range args.RegularFiles {
		if !IsSource(src) {
			continue
		}
		content, err := common.ReadSource(filepath.Join(args.Dir, src))
		if err != nil {
			return found, err
		}
		file := parsed.get(content)
		if file.drivesTests() && !programs[src] && !IsTestSource(src) {
			found.mains[src] = true
		}
		test := IsTestSource(src) || file.definesQtTest()
		if !test && IsNamedForTests(src) {
			test, err = reachesTestFramework(args, parsed, src, content)
			if err != nil {
				return found, err
			}
		}
		if test && !programs[src] && !found.mains[src] {
			found.tests[src] = true
			needsMain = needsMain || !file.main && !file.definesQtTest()
		}
		output := strings.TrimSuffix(src, path.Ext(src)) + mocExt
		if file.definesQtMeta() && slices.Contains(file.quoted, output) {
			found.mocs[src] = output
		}
	}
	if !needsMain {
		for src := range found.mains {
			if IsNamedForTests(src) {
				found.tests[src] = true
			}
		}
		clear(found.mains)
	}
	return found, nil
}

func programSources(args language.GenerateArgs) map[string]bool {
	sources := map[string]bool{}
	if args.File == nil {
		return sources
	}
	for _, r := range args.File.Rules {
		if r.Kind() == BinaryKind || r.Kind() == QtBinaryKind {
			for _, src := range common.LocalSources(args.File, r, sourcesField) {
				sources[src] = true
			}
		}
	}
	return sources
}

func (q qtSources) isTest(src string) bool { return IsTestSource(src) || q.tests[src] }

func (q qtSources) withoutOutputs(imports []string) []string {
	outputs := slices.Collect(maps.Values(q.mocs))
	return slices.DeleteFunc(imports, func(name string) bool { return slices.Contains(outputs, name) })
}

func (q qtSources) setMocSources(args language.GenerateArgs, r *rule.Rule) {
	var sources []string
	for _, src := range r.AttrStrings(sourcesField) {
		if _, ok := q.mocs[src]; ok {
			sources = append(sources, src)
		}
	}
	setListed(args, r, mocSrcs, sources, func(name string) bool { return !slices.Contains(args.RegularFiles, name) })
}

func makeTest(args language.GenerateArgs, name, src string, content []byte, parsed lexCache) (*rule.Rule, error) {
	r := rule.NewRule(TestKind, name)
	r.SetAttr("srcs", []string{src})
	contents := map[string][]byte{src: content}
	written := common.ExistingRule(args.File, QtTestKind, name)
	if written != nil {
		headers, err := ownHeaders(args, written)
		if err != nil {
			return nil, err
		}
		maps.Copy(contents, headers)
		r.SetKind(QtTestKind)
		setListed(args, r, mocHdrs, nil, common.NewEntries(args, ccKinds).Gone)
	} else if common.ExistingRule(args.File, TestKind, name) == nil {
		headers, err := companionMocHeaders(args, src, parsed)
		if err != nil {
			return nil, err
		}
		if len(headers) > 0 {
			r.SetAttr(mocHdrs, slices.Sorted(maps.Keys(headers)))
			maps.Copy(contents, headers)
		}
	}
	if written == nil && r.Attr(mocHdrs) == nil && !usesQt(parsed, contents) {
		return r, nil
	}
	r.SetKind(QtTestKind)
	return r, setQtModules(args.File, r, parsed, contents, "core", "test")
}
