package common

import (
	"cmp"
	"errors"
	"io/fs"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	sdkAttr       = "project_sdk"
	namespaceAttr = "root_namespace"
	assetsAttr    = "static_web_assets"
	assetsDir     = "wwwroot/"
	razorExt      = ".razor"
	razorImports  = "_Imports.razor"
)

var razorSDKs = map[string]string{
	"microsoft.net.sdk.web":               "web",
	"microsoft.net.sdk.razor":             "razor",
	"microsoft.net.sdk.blazorwebassembly": "blazorwasm",
}

var (
	razorExts     = []string{razorExt, ".cshtml"}
	scopedExts    = []string{".razor.css", ".cshtml.css"}
	razorDeclared = regexp.MustCompile(`(?m)^[ \t]*@namespace[ \t]+([A-Za-z_][\w.]*)`)
	notNamespace  = regexp.MustCompile(`[^\p{L}\p{N}_.]`)
	razorUsing    = regexp.MustCompile(`(?m)^[ \t]*@using[ \t]+(?:static[ \t]+)?(?:\w+[ \t]*=[ \t]*)?([A-Za-z_][\w.]*)[ \t]*;?[ \t]*\r?$`)
)

type razorProject struct {
	sdk       string
	namespace string
	sources   []string
	usings    []string
	assets    bool
}

var dotnetKinds = []string{"csharp_library", "csharp_binary", "csharp_test", "fsharp_library", "fsharp_binary", "fsharp_test"}

func init() {
	RegisterWrittenAttr(frameworkAttr, dotnetKinds, onlyValue([]string{aspNetCoreApp}))
	RegisterWrittenAttr(assetsAttr, dotnetKinds, onlyValue(assetsGlob()))
	RegisterWrittenAttr(sdkAttr, dotnetKinds, textValue(fromProjectFile(func(p dotnetProject, _ string) string { return p.razorSDK() })))
	RegisterWrittenAttr(namespaceAttr, dotnetKinds, textValue(fromProjectFile(dotnetProject.rootNamespace)))
}

func assetsGlob() rule.GlobValue { return rule.GlobValue{Patterns: []string{assetsDir + "**"}} }

func fromProjectFile(derive func(p dotnetProject, file string) string) func(args language.GenerateArgs, r *rule.Rule, value string) bool {
	return func(args language.GenerateArgs, _ *rule.Rule, value string) bool {
		return slices.ContainsFunc(projectFiles(args), func(file string) bool {
			project, err := readDotnetProject(absPath(args.Config, file))
			return err == nil && derive(project, file) == value
		})
	}
}

func (p dotnetProject) razorSDK() string {
	names := strings.Split(p.SDK, ";")
	for _, sdk := range p.Packages {
		names = append(names, sdk.Name)
	}
	for _, sdk := range names {
		name, _, _ := strings.Cut(sdk, "/")
		if found := razorSDKs[strings.ToLower(strings.TrimSpace(name))]; found != "" {
			return found
		}
	}
	return ""
}

func (p dotnetProject) rootNamespace(file string) string {
	written := ""
	for _, group := range p.Properties {
		written = cmp.Or(strings.TrimSpace(group.RootNamespace), written)
	}
	if written == "" || strings.Contains(written, "$(") {
		written = strings.TrimSuffix(path.Base(file), path.Ext(file))
	}
	return strings.ReplaceAll(written, " ", "_")
}

func (s ClassLangSpec) razorProject(args language.GenerateArgs) (found razorProject, unread string, err error) {
	if s.Projects == nil || !slices.Contains(s.Exts, ".cs") || !s.Projects.IsRoot(args.Config, args.Rel) {
		return found, "", nil
	}
	for _, file := range projectFiles(args) {
		project, readErr := readDotnetProject(absPath(args.Config, file))
		if readErr != nil || project.razorSDK() == "" {
			continue
		}
		found.sdk, found.namespace = project.razorSDK(), project.rootNamespace(file)
	}
	if found.sdk == "" {
		return found, "", nil
	}
	var views []string
	err = s.Projects.walk(args.Config, args.Rel, func(name string) {
		switch {
		case strings.HasPrefix(name, assetsDir):
			found.assets = true
		case HasExt(name, razorExts):
			views = append(views, name)
			found.sources = append(found.sources, name)
		case HasExt(name, scopedExts):
			found.sources = append(found.sources, name)
		}
	})
	if err != nil {
		return found, ".", err
	}
	for _, name := range views {
		content, readErr := ReadText(filepath.Join(args.Dir, filepath.FromSlash(name)))
		if readErr != nil {
			return found, name, readErr
		}
		for _, match := range razorUsing.FindAllSubmatch(content, -1) {
			found.usings = UnionStrings(found.usings, []string{string(match[1])})
		}
	}
	return found, "", nil
}

func (s ClassLangSpec) razorRule(rules []*rule.Rule) *rule.Rule {
	for _, kind := range []string{s.MainRule, s.LibraryKind} {
		if at := slices.IndexFunc(rules, func(r *rule.Rule) bool { return r.Kind() == kind }); at >= 0 {
			return rules[at]
		}
	}
	return nil
}

func (p razorProject) apply(args language.GenerateArgs, r *rule.Rule, set ImportSet) ImportSet {
	if p.sdk == "" {
		return set
	}
	old := ExistingRule(args.File, r.Kind(), r.Name())
	unset := func(attr string) bool { return r.Attr(attr) == nil && (old == nil || old.Attr(attr) == nil) }
	if unset(sdkAttr) {
		r.SetAttr(sdkAttr, p.sdk)
	}
	if p.assets && unset(assetsAttr) {
		r.SetAttr(assetsAttr, assetsGlob())
	}
	if len(p.sources) == 0 {
		return set
	}
	r.SetAttr("srcs", UnionStrings(r.AttrStrings("srcs"), p.sources))
	if p.namespace != strings.ReplaceAll(r.Name(), " ", "_") && unset(namespaceAttr) {
		r.SetAttr(namespaceAttr, p.namespace)
	}
	added := slices.DeleteFunc(slices.Clone(p.usings), func(name string) bool { return slices.Contains(set.Names, name) })
	return set.WithOptional(added...)
}

func razorNamespace(dir, src string, r *rule.Rule) (namespace, unread string, err error) {
	root := cmp.Or(r.AttrString(namespaceAttr), r.Name())
	folder := path.Dir(src)
	declaring := []string{src}
	for at := folder; ; at = path.Dir(at) {
		declaring = append(declaring, path.Join(at, razorImports))
		if at == "." {
			break
		}
	}
	for i, file := range declaring {
		content, readErr := ReadText(filepath.Join(dir, filepath.FromSlash(file)))
		if errors.Is(readErr, fs.ErrNotExist) {
			continue
		}
		if readErr != nil {
			return "", file, readErr
		}
		match := razorDeclared.FindSubmatch(content)
		if match == nil {
			continue
		}
		if i == 0 {
			return string(match[1]), "", nil
		}
		below := folder
		if parent := path.Dir(file); parent != "." {
			below = cmp.Or(strings.TrimPrefix(strings.TrimPrefix(folder, parent), "/"), ".")
		}
		return joinNamespace(string(match[1]), below), "", nil
	}
	return joinNamespace(root, folder), "", nil
}

func joinNamespace(base, folder string) string {
	if folder != "." {
		base += "." + strings.ReplaceAll(folder, "/", ".")
	}
	return notNamespace.ReplaceAllString(base, "_")
}

func (s ClassLangSpec) lostProgram(args language.GenerateArgs, name string) bool {
	old := ExistingRule(args.File, s.MainRule, name)
	if old == nil || old.ShouldKeep() || HasComputedSources(old) {
		return false
	}
	lost := false
	for _, src := range LocalSources(args.File, old, "srcs") {
		if !HasExt(src, s.Exts) {
			continue
		}
		if sourceOnDisk(args.Dir, src) {
			return false
		}
		lost = true
	}
	return lost
}
