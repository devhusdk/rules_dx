package common

import (
	"cmp"
	_ "embed"
	"io/fs"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	frameworkAttr = "framework_references"
	aspNetCore    = "Microsoft.AspNetCore"
	aspNetCoreApp = aspNetCore + ".App"
	webSDK        = "Microsoft.NET.Sdk.Web"
)

//go:embed aspnetcore_namespaces.txt
var aspNetCoreNamespacesTxt string

var aspNetCoreNamespaces = parseNamespaceList(aspNetCoreNamespacesTxt)

func isAspNetCorePlatform(name string) bool {
	_, ok := aspNetCoreNamespaces[name]
	return ok || isRuntimeExtension(name)
}

var dotnetProjectExts = []string{".csproj", ".fsproj"}

type dotnetProject struct {
	SDK      string `xml:"Sdk,attr"`
	Packages []struct {
		Name string `xml:"Name,attr"`
	} `xml:"Sdk"`
	Properties []struct {
		OutputType    string `xml:"OutputType"`
		RootNamespace string `xml:"RootNamespace"`
	} `xml:"PropertyGroup"`
	Items []struct {
		References []projectInclude `xml:"ProjectReference"`
		Packages   []projectInclude `xml:"PackageReference"`
		Frameworks []projectInclude `xml:"FrameworkReference"`
		Compiles   []projectInclude `xml:"Compile"`
	} `xml:"ItemGroup"`
}

type projectInclude struct {
	Include   string `xml:"Include,attr"`
	Output    string `xml:"OutputItemType,attr"`
	Reference string `xml:"ReferenceOutputAssembly,attr"`
}

func (i projectInclude) linked() bool {
	return !strings.EqualFold(i.Output, "Analyzer") && !strings.EqualFold(i.Reference, "false")
}

func readDotnetProject(file string) (dotnetProject, error) {
	var project dotnetProject
	content, err := ReadSource(file)
	if err != nil {
		return project, err
	}
	return project, NewXMLDecoder(content).Decode(&project)
}

func (p dotnetProject) referenced(dir string) []string {
	var out []string
	for _, item := range p.Items {
		for _, reference := range item.References {
			out = append(out, path.Join(dir, strings.ReplaceAll(reference.Include, "\\", "/")))
		}
	}
	return out
}

func (p dotnetProject) linked(dir string) []string {
	var out []string
	for _, item := range p.Items {
		for _, reference := range item.References {
			if reference.linked() {
				out = append(out, path.Join(dir, strings.ReplaceAll(reference.Include, "\\", "/")))
			}
		}
	}
	return out
}

func (p dotnetProject) webProgram() bool {
	isWeb := func(sdk string) bool {
		name, _, _ := strings.Cut(sdk, "/")
		return strings.EqualFold(strings.TrimSpace(name), webSDK)
	}
	if slices.ContainsFunc(strings.Split(p.SDK, ";"), isWeb) {
		return true
	}
	for _, sdk := range p.Packages {
		if isWeb(sdk.Name) {
			return true
		}
	}
	return false
}

func (p dotnetProject) web() bool {
	for _, item := range p.Items {
		for _, framework := range item.Frameworks {
			if strings.EqualFold(framework.Include, aspNetCoreApp) {
				return true
			}
		}
	}
	return p.webProgram()
}

type dotnetSettings struct {
	web      bool
	packages []string
}

func projectSettings(c *config.Config, files []string) dotnetSettings {
	var settings dotnetSettings
	seen := make(map[string]bool)
	for len(files) > 0 {
		file := files[0]
		files = files[1:]
		if seen[file] {
			continue
		}
		seen[file] = true
		project := Cached(c, "dotnet_project", file, func() dotnetProject {
			read, err := readDotnetProject(absPath(c, file))
			if err != nil {
				NoteSkipped("dotnet", file, err)
			}
			return read
		})
		settings.web = settings.web || project.web()
		for _, item := range project.Items {
			for _, pkg := range item.Packages {
				if pkg.Include != "" {
					settings.packages = append(settings.packages, pkg.Include)
				}
			}
		}
		files = append(files, project.referenced(path.Dir(file))...)
	}
	return settings
}

func (p dotnetProject) program() bool {
	output := ""
	for _, group := range p.Properties {
		output = cmp.Or(strings.TrimSpace(group.OutputType), output)
	}
	if output == "" {
		return p.webProgram()
	}
	return strings.EqualFold(output, "Exe") || strings.EqualFold(output, "WinExe")
}

func programProject(c *config.Config, rel string) bool {
	entries, err := readDir(c, rel)
	return err == nil && slices.ContainsFunc(entries, func(e fs.DirEntry) bool {
		if e.IsDir() || !slices.Contains(dotnetProjectExts, path.Ext(e.Name())) {
			return false
		}
		project, readErr := readDotnetProject(absPath(c, path.Join(rel, e.Name())))
		return readErr == nil && project.program()
	})
}

func compileOrder(args language.GenerateArgs) map[string]int {
	order := make(map[string]int)
	for _, file := range projectFiles(args) {
		project, err := readDotnetProject(absPath(args.Config, file))
		if err != nil {
			continue
		}
		for _, item := range project.Items {
			for _, source := range item.Compiles {
				name := path.Clean(strings.ReplaceAll(source.Include, "\\", "/"))
				if _, listed := order[name]; source.Include != "" && !listed {
					order[name] = len(order) + 1
				}
			}
		}
	}
	return order
}

func projectFiles(args language.GenerateArgs) []string {
	var out []string
	for _, file := range args.RegularFiles {
		if !strings.Contains(file, "/") && slices.Contains(dotnetProjectExts, path.Ext(file)) {
			out = append(out, path.Join(args.Rel, file))
		}
	}
	return out
}

func (s ClassLangSpec) importsAspNetCore(c *config.Config, name string) bool {
	if name != aspNetCore && !strings.HasPrefix(name, aspNetCore+".") || mappedByOverride(c, s.LanguageName, s.Candidates, name) {
		return false
	}
	if isAspNetCorePlatform(name) {
		labels, _ := ExternalLabels(c, "nuget", name)
		return !slices.ContainsFunc(labels, func(l label.Label) bool {
			return strings.HasPrefix(strings.ToLower(name)+".", l.Pkg+".")
		})
	}
	parent := strings.TrimSuffix(name, path.Ext(name))
	return parent != aspNetCore && isAspNetCorePlatform(parent)
}

func writtenWeb(r *rule.Rule) bool {
	return slices.Contains(ListedStrings(r.Attr(frameworkAttr)), aspNetCoreApp) || r.AttrString("project_sdk") == "web"
}

func (s ClassLangSpec) setFramework(args language.GenerateArgs, r *rule.Rule, sources []ParsedSource, web bool) bool {
	if r.Attr(frameworkAttr) != nil {
		return writtenWeb(r)
	}
	if old := ExistingRule(args.File, r.Kind(), r.Name()); old != nil {
		if old.Attr(frameworkAttr) != nil {
			r.SetAttr(frameworkAttr, old.Attr(frameworkAttr))
		}
		if old.Attr(frameworkAttr) != nil || writtenWeb(old) {
			return writtenWeb(old)
		}
	}
	web = web || slices.ContainsFunc(sources, func(src ParsedSource) bool {
		return slices.ContainsFunc(src.Imports, func(name string) bool { return s.importsAspNetCore(args.Config, name) })
	})
	if web {
		r.SetAttr(frameworkAttr, []string{aspNetCoreApp})
	}
	return web
}

func (spec SingleDirSpec) withGlobals(args language.GenerateArgs) (shared SingleDirSpec, unread string, err error) {
	spec.Globals = make(map[string]ParsedSource)
	for _, file := range args.RegularFiles {
		if !spec.IsSource(file) {
			continue
		}
		content, readErr := ReadText(filepath.Join(args.Dir, filepath.FromSlash(file)))
		if readErr != nil {
			return spec, file, readErr
		}
		if parsed := spec.Parse(content); parsed.GlobalUsings {
			spec.Globals[file] = parsed
		}
	}
	tests := *spec.Tests
	tests.globals = spec.Globals
	spec.Tests = &tests
	return spec, "", nil
}

func withoutGlobals(files []string, globals map[string]ParsedSource) []string {
	if len(globals) == 0 {
		return files
	}
	return slices.DeleteFunc(slices.Clone(files), func(file string) bool {
		_, global := globals[strings.TrimPrefix(file, ":")]
		return global
	})
}

func (spec SingleDirSpec) globalSources(sources []string) []string {
	return slices.DeleteFunc(slices.Clone(sources), func(file string) bool {
		_, global := spec.Globals[file]
		return !global
	})
}

func (spec SingleDirSpec) globalImports(files []string) []string {
	var out []string
	for _, file := range files {
		out = append(out, spec.Globals[file].Imports...)
	}
	return out
}
