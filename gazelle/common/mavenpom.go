package common

import (
	"encoding/xml"
	"fmt"
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const (
	pomFile          = "pom.xml"
	compilerPlugin   = "maven-compiler-plugin"
	surefirePlugin   = "maven-surefire-plugin"
	surefireDefault  = "default-test"
	excludesSetting  = "excludes"
	includesSetting  = "includes"
	testExcludes     = "testExcludes"
	maxPropertyDepth = 16
)

var compilerExcludes = map[string]struct{ execution, setting string }{
	mainSourceSet: {"default-compile", excludesSetting},
	testSourceSet: {"default-testCompile", testExcludes},
}

type pomList struct {
	XMLName  xml.Name
	Children string `xml:"combine.children,attr"`
	Self     string `xml:"combine.self,attr"`
	Text     string `xml:",chardata"`
	Items    []struct {
		Text string `xml:",chardata"`
	} `xml:",any"`
}

type pomConfiguration struct {
	Settings []pomList `xml:",any"`
}

type pomExecution struct {
	ID            string           `xml:"id"`
	Configuration pomConfiguration `xml:"configuration"`
}

type pomPlugin struct {
	ArtifactID    string           `xml:"artifactId"`
	Inherited     string           `xml:"inherited"`
	Configuration pomConfiguration `xml:"configuration"`
	Executions    []pomExecution   `xml:"executions>execution"`
}

type pomProject struct {
	XMLName    xml.Name `xml:"project"`
	ArtifactID string   `xml:"artifactId"`
	Parent     *struct {
		ArtifactID   string  `xml:"artifactId"`
		RelativePath *string `xml:"relativePath"`
	} `xml:"parent"`
	Properties struct {
		Entries []pomList `xml:",any"`
	} `xml:"properties"`
	Plugins []pomPlugin `xml:"build>plugins>plugin"`
	Managed []pomPlugin `xml:"build>pluginManagement>plugins>plugin"`
}

type pomSettings map[string][]string

type mavenPlugin struct {
	settings   pomSettings
	executions map[string]pomSettings
}

type mavenExcludes struct {
	compiler, surefire mavenPlugin
	file               string
	err                error
}

func readPom(c *config.Config, file string) (project pomProject, found bool, err error) {
	exists, dir, err := pathKind(c, file)
	if err != nil || !exists || dir {
		return pomProject{}, false, err
	}
	content, err := ReadSource(absPath(c, file))
	if err != nil {
		return pomProject{}, false, err
	}
	err = NewXMLDecoder(content).Decode(&project)
	return project, err == nil, err
}

func pomParent(c *config.Config, file string, project pomProject) (string, error) {
	if project.Parent == nil {
		return "", nil
	}
	relative := "../" + pomFile
	if project.Parent.RelativePath != nil {
		relative = strings.TrimSpace(*project.Parent.RelativePath)
	}
	parent := path.Join(path.Dir(file), relative)
	if relative == "" || parent == ".." || strings.HasPrefix(parent, "../") {
		return "", nil
	}
	_, dir, err := pathKind(c, parent)
	if dir {
		parent = path.Join(parent, pomFile)
	}
	return parent, err
}

func pomChain(c *config.Config, file string) (chain []pomProject, failed string, err error) {
	visited := make(map[string]bool)
	artifact := ""
	for file != "" && !visited[file] {
		visited[file] = true
		project, found, readErr := readPom(c, file)
		if readErr != nil {
			return nil, file, readErr
		}
		if !found || len(chain) > 0 && strings.TrimSpace(project.ArtifactID) != artifact {
			break
		}
		chain = append(chain, project)
		if project.Parent != nil {
			artifact = strings.TrimSpace(project.Parent.ArtifactID)
		}
		parent, parentErr := pomParent(c, file, project)
		if parentErr != nil {
			return nil, file, parentErr
		}
		file = parent
	}
	return chain, "", nil
}

var pomProperty = regexp.MustCompile(`\$\{([^${}]+)\}`)

func expandProperties(text string, properties map[string]string) (string, bool) {
	for range maxPropertyDepth {
		if !strings.Contains(text, "${") {
			return text, true
		}
		text = pomProperty.ReplaceAllStringFunc(text, func(use string) string {
			if value, ok := properties[strings.TrimSuffix(strings.TrimPrefix(use, "${"), "}")]; ok {
				return value
			}
			return use
		})
	}
	return "", false
}

func (l pomList) values(properties map[string]string) []string {
	var out []string
	for _, item := range l.Items {
		if value, ok := expandProperties(strings.TrimSpace(item.Text), properties); ok && value != "" {
			out = append(out, value)
		}
	}
	return out
}

type pomMerge struct {
	properties map[string]string
	closed     map[string]bool
}

func (m pomMerge) add(into pomSettings, scope string, from pomConfiguration) {
	for _, list := range from.Settings {
		name := list.XMLName.Local
		key := scope + "/" + name
		if m.closed[key] {
			continue
		}
		if into[name] == nil && list.Self == "override" {
			into[name] = []string{}
		}
		into[name] = append(into[name], list.values(m.properties)...)
		m.closed[key] = list.Self == "override" || len(list.Items) > 0 && list.Children != "append"
	}
}

func (m pomMerge) plugin(chain []pomProject, artifact string) mavenPlugin {
	merged := mavenPlugin{settings: make(pomSettings), executions: make(map[string]pomSettings)}
	for _, section := range []func(pomProject) []pomPlugin{
		func(project pomProject) []pomPlugin { return project.Plugins },
		func(project pomProject) []pomPlugin { return project.Managed },
	} {
		for depth, project := range chain {
			for _, plugin := range section(project) {
				if strings.TrimSpace(plugin.ArtifactID) != artifact || depth > 0 && strings.TrimSpace(plugin.Inherited) == "false" {
					continue
				}
				m.add(merged.settings, artifact, plugin.Configuration)
				for _, execution := range plugin.Executions {
					id := strings.TrimSpace(execution.ID)
					if merged.executions[id] == nil {
						merged.executions[id] = make(pomSettings)
					}
					m.add(merged.executions[id], artifact+"/"+id, execution.Configuration)
				}
			}
		}
	}
	return merged
}

func (p mavenPlugin) setting(execution, name string) []string {
	if own := p.executions[execution][name]; own != nil {
		return own
	}
	return p.settings[name]
}

func mavenExcludesOf(c *config.Config, module string) mavenExcludes {
	return Cached(c, "maven excludes", module, func() mavenExcludes {
		file := path.Join(module, pomFile)
		chain, failed, err := pomChain(c, file)
		if err != nil {
			return mavenExcludes{file: failed, err: fmt.Errorf("find the excluded files: %w", err)}
		}
		merge := pomMerge{properties: make(map[string]string), closed: make(map[string]bool)}
		for _, project := range chain {
			for _, entry := range project.Properties.Entries {
				if _, set := merge.properties[entry.XMLName.Local]; !set {
					merge.properties[entry.XMLName.Local] = strings.TrimSpace(entry.Text)
				}
			}
		}
		return mavenExcludes{compiler: merge.plugin(chain, compilerPlugin), surefire: merge.plugin(chain, surefirePlugin)}
	})
}

func inSourceRoot(name string) (module, set, below string, ok bool) {
	module, set, ok = mavenModule(path.Dir(name))
	if !ok {
		return "", "", "", false
	}
	rest, ok := strings.CutPrefix(name, path.Join(module, "src", set)+"/")
	_, below, nested := strings.Cut(rest, "/")
	return module, set, below, ok && nested
}

func mavenPattern(pattern string) string {
	pattern = strings.TrimPrefix(strings.ReplaceAll(pattern, `\`, "/"), "/")
	if strings.HasSuffix(pattern, "/") {
		return pattern + "**"
	}
	return pattern
}

func leftOutByCompiler(c *config.Config, name string) bool {
	if path.Ext(name) != ".java" {
		return false
	}
	module, set, below, ok := inSourceRoot(name)
	by, compiled := compilerExcludes[set]
	if !ok || !compiled {
		return false
	}
	return slices.ContainsFunc(mavenExcludesOf(c, module).compiler.setting(by.execution, by.setting), func(pattern string) bool {
		return MatchGlob(mavenPattern(pattern), below)
	})
}

func surefirePattern(pattern string) string {
	pattern = mavenPattern(strings.TrimSpace(pattern))
	for _, ext := range []string{".java", ".class"} {
		pattern = strings.TrimSuffix(pattern, ext)
	}
	if !strings.Contains(pattern, "/") {
		return "**/" + strings.ReplaceAll(pattern, ".", "/")
	}
	return pattern
}

func surefireMatches(patterns []string, class string) bool {
	return slices.ContainsFunc(patterns, func(entry string) bool {
		if strings.HasPrefix(entry, "%") {
			return false
		}
		return slices.ContainsFunc(strings.Split(entry, ","), func(pattern string) bool {
			return !strings.ContainsAny(pattern, "#!") && MatchGlob(surefirePattern(pattern), class)
		})
	})
}

func leftOutBySurefire(c *config.Config, name string) bool {
	module, set, below, ok := inSourceRoot(name)
	if !ok || set != testSourceSet {
		return false
	}
	class := strings.TrimSuffix(below, path.Ext(below))
	surefire := mavenExcludesOf(c, module).surefire
	if !surefireMatches(surefire.setting(surefireDefault, excludesSetting), class) {
		return false
	}
	for execution := range surefire.executions {
		includes := surefire.setting(execution, includesSetting)
		if execution != surefireDefault && !surefireMatches(surefire.setting(execution, excludesSetting), class) &&
			(len(includes) == 0 || surefireMatches(includes, class)) {
			return false
		}
	}
	return true
}
