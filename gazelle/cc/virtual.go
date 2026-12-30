package cc

import (
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	implementationName = "cc_implementation"
	folderName         = "cc_implementation_folder"
	rootName           = "cc_implementation_root"
	includeDir         = "include"
	cppTag             = "c++"
)

func under(dir, file string) (string, bool) {
	if dir == "" || dir == "." {
		return file, true
	}
	return strings.CutPrefix(file, strings.TrimSuffix(dir, "/")+"/")
}

func includePaths(pkg string, r *rule.Rule, headers []string) []string {
	strip, prefix := r.AttrString("strip_include_prefix"), strings.TrimPrefix(r.AttrString("include_prefix"), "/")
	stripped := strip != "" || prefix != ""
	if absolute, ok := strings.CutPrefix(strip, "/"); ok {
		strip = strings.TrimPrefix(absolute, "/")
	} else {
		strip = path.Join(pkg, strip)
	}
	var paths []string
	for _, header := range headers {
		file := path.Join(pkg, header)
		if rest, ok := under(strip, file); ok && stripped {
			paths = append(paths, path.Join(prefix, rest))
		}
		for _, dir := range r.AttrStrings("includes") {
			if rest, ok := under(path.Join(pkg, dir), file); ok {
				paths = append(paths, rest)
			}
		}
	}
	return paths
}

const stripIncludePrefix = "strip_include_prefix"

func setIncludeRoot(args language.GenerateArgs, rep common.Reporter, r *rule.Rule) {
	if r.Attr("hdrs") == nil || common.ExistingRule(args.File, r.Kind(), r.Name()) != nil {
		return
	}
	root := includeRoot(args.Rel)
	if root == "" {
		root = namedIncludeRoot(args, rep)
	}
	if root != "" {
		r.SetAttr(stripIncludePrefix, root)
	}
}

func namedIncludeRoot(args language.GenerateArgs, rep common.Reporter) string {
	parent := path.Dir(args.Rel)
	if args.Config == nil || args.Rel == "" || parent == "." {
		return ""
	}
	return common.Cached(args.Config, "include root", parent, func() string {
		named, err := childrenNameThemselves(args.Config.RepoRoot, parent)
		if err != nil {
			common.FailRead(rep.Fail, languageName, args.Rel, parent, err)
		}
		if !named {
			return ""
		}
		return "/" + parent
	})
}

func childrenNameThemselves(repoRoot, parent string) (bool, error) {
	at := func(file string) string { return filepath.Join(repoRoot, filepath.FromSlash(file)) }
	isFile := func(file string) bool {
		info, err := os.Stat(at(file))
		return err == nil && info.Mode().IsRegular()
	}
	children, err := os.ReadDir(at(parent))
	if err != nil {
		return false, err
	}
	for _, child := range children {
		if !child.IsDir() {
			continue
		}
		dir := path.Join(parent, child.Name())
		files, listErr := os.ReadDir(at(dir))
		if listErr != nil {
			return false, listErr
		}
		for _, file := range files {
			if !file.Type().IsRegular() || !IsHeader(file.Name()) && !IsSource(file.Name()) {
				continue
			}
			content, readErr := common.ReadOptional(at(path.Join(dir, file.Name())))
			if readErr != nil {
				return false, readErr
			}
			parsed := lex(content)
			if slices.ContainsFunc(slices.Concat(parsed.quoted, parsed.systemPaths()), func(include string) bool {
				return strings.HasPrefix(include, child.Name()+"/") && isFile(path.Join(parent, include)) && !isFile(path.Join(dir, include)) && !isFile(include)
			}) {
				return true, nil
			}
		}
	}
	return false, nil
}

func includeRoot(rel string) string {
	parts := strings.Split(rel, "/")
	at := slices.Index(parts, includeDir)
	if at < 0 {
		return ""
	}
	return "/" + path.Join(parts[:at+1]...)
}

var cppDeclarationRe = regexp.MustCompile(`(?m)^\s*(namespace(\s+[\w:]+)?\s*\{|template\s*<|class\s+\w+(\s+final)?\s*(\{|:[^;]*$))`)

func setHeaderLanguage(r *rule.Rule, parsed lexCache, contents map[string][]byte) {
	if r.Attr("srcs") != nil {
		return
	}
	for _, header := range r.AttrStrings("hdrs") {
		if path.Ext(header) == ".h" && cppDeclarationRe.Match(unconditional(parsed.get(contents[header]).code)) {
			r.SetAttr("tags", []string{cppTag})
			return
		}
	}
}

func (l *ccLang) implementedHeaders(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if f == nil || r.Kind() != LibraryKind && r.Kind() != QtLibraryKind {
		return nil
	}
	var specs []resolve.ImportSpec
	var includes []string
	parsed := lexCache{}
	for _, src := range common.LocalSources(f, r, "srcs") {
		if !IsSource(src) {
			continue
		}
		content, err := common.ReadOptional(filepath.Join(filepath.Dir(f.Path), filepath.FromSlash(src)))
		if err != nil {
			l.FailRead(f.Pkg, src, err)
		}
		source := parsed.get(content)
		if source.drivesTests() {
			specs = append(specs, resolve.ImportSpec{Lang: testMainName, Imp: f.Pkg})
		}
		folder := path.Base(path.Dir(path.Join(f.Pkg, src)))
		for _, include := range slices.Concat(source.quoted, source.systemPaths()) {
			includes = append(includes, include)
			header := declaringHeader(include)
			if spec := (resolve.ImportSpec{Lang: implementationName, Imp: header}); stem(header) == stem(src) && !slices.Contains(specs, spec) {
				specs = append(specs, spec)
			}
			if path.Base(path.Dir(include)) == folder {
				specs = append(specs, resolve.ImportSpec{Lang: folderName, Imp: include})
			}
			if r.Attr("hdrs") == nil && r.Attr(mocHdrs) == nil && belowIncludeRoot(c.RepoRoot, f.Pkg, include) {
				specs = append(specs, resolve.ImportSpec{Lang: rootName, Imp: include})
			}
		}
	}
	l.libraryIncludes[label.New("", f.Pkg, r.Name())] = slices.Concat(includes, l.publicIncludes(f, r, parsed))
	return specs
}

func (l *ccLang) publicIncludes(f *rule.File, r *rule.Rule, parsed lexCache) []string {
	var includes []string
	for _, header := range common.LocalSources(f, r, "hdrs") {
		content, err := common.ReadOptional(filepath.Join(filepath.Dir(f.Path), filepath.FromSlash(header)))
		if err != nil {
			l.FailRead(f.Pkg, header, err)
		}
		source := parsed.get(content)
		includes = append(includes, path.Join(f.Pkg, header))
		includes = append(includes, includePaths(f.Pkg, r, []string{header})...)
		includes = append(includes, source.quoted...)
		includes = append(includes, source.systemPaths()...)
	}
	return includes
}

func belowIncludeRoot(repoRoot, pkg, include string) bool {
	if path.Dir(include) == "." {
		return false
	}
	roots := []string{pkg}
	if path.Base(pkg) == "src" {
		roots = append(roots, path.Join(path.Dir(pkg), "include"))
	}
	return slices.ContainsFunc(roots, func(root string) bool {
		info, err := os.Stat(filepath.Join(repoRoot, filepath.FromSlash(path.Join(root, include))))
		return err == nil && info.Mode().IsRegular()
	})
}

func stem(file string) string {
	return strings.TrimSuffix(path.Base(file), path.Ext(file))
}

func declaringHeader(include string) string {
	ext := path.Ext(include)
	name := strings.TrimSuffix(include, ext)
	for _, suffix := range []string{"-inl", "_inl"} {
		if header, ok := strings.CutSuffix(name, suffix); ok {
			return header + ext
		}
	}
	return include
}

func implementation(c *config.Config, ix *resolve.RuleIndex, include string) (label.Label, bool) {
	for _, lang := range []string{implementationName, folderName, rootName} {
		matches := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: lang, Imp: include}, languageName)
		if len(matches) > 0 {
			return matches[0].Label, len(matches) == 1
		}
	}
	return label.NoLabel, false
}

func declares(c *config.Config, ix *resolve.RuleIndex, library label.Label, include string) bool {
	matches := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: include}, languageName)
	return slices.ContainsFunc(matches, func(match resolve.FindResult) bool { return match.Label == library })
}

func (l *ccLang) implementations(c *config.Config, ix *resolve.RuleIndex, includes, linked []string, from label.Label) []string {
	var found []string
	seen := map[label.Label]bool{label.New("", from.Pkg, from.Name): true}
	walked := map[label.Label]bool{}
	pending := slices.Clone(includes)
	walk := func(library label.Label) {
		if !walked[library] {
			walked[library] = true
			pending = append(pending, l.libraryIncludes[library]...)
		}
	}
	for _, dep := range linked {
		if name, local := strings.CutPrefix(dep, ":"); local {
			walk(label.New("", from.Pkg, name))
		}
	}
	for i := 0; i < len(pending); i++ {
		if matches := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: pending[i]}, languageName); len(matches) == 1 {
			walk(label.New("", matches[0].Label.Pkg, matches[0].Label.Name))
		}
		library, ok := implementation(c, ix, pending[i])
		key := label.New("", library.Pkg, library.Name)
		if !ok || seen[key] {
			continue
		}
		seen[key] = true
		if !declares(c, ix, library, pending[i]) {
			found = append(found, library.Rel(from.Repo, from.Pkg).String())
		}
		walk(key)
	}
	return found
}
