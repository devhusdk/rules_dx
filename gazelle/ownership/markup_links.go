package ownership

import (
	"path"
	"regexp"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var (
	rstTargets = []*regexp.Regexp{
		regexp.MustCompile("<([^<>`]+)>`_"),
		regexp.MustCompile(`(?m)^[ \t]*__[ \t]+(.+)$`),
		regexp.MustCompile(`(?m)^[ \t]*:target:[ \t]+(.+)$`),
	}
	rstNamedTarget = regexp.MustCompile("^([ \t]*)\\.\\. _(?:`[^`]+`|.*?):(?:[ \t]+(.*))?$")
	rstFiles       = regexp.MustCompile(`(?m)^[ \t]*\.\. .*\b(?:figure|image|include|literalinclude)::[ \t]+(.+?)[ \t]*$`)
	rstEscape      = regexp.MustCompile(`\\\s?`)

	asciidocTargets = []*regexp.Regexp{
		regexp.MustCompile(`\b(?:include::|link:|xref:)([^\s\[\]]+)\[`),
		regexp.MustCompile(`\blink:\+\+([^\n]+?)\+\+\[`),
		regexp.MustCompile(`<<([^\n,<>]+)`),
	}
	asciidocMedia     = regexp.MustCompile(`\b(?:audio|image|video)::?([^\n\[\]]+)\[`)
	asciidocImagesDir = regexp.MustCompile(`(?m)^:imagesdir:[ \t]+(\S+)`)

	markupExtensions = []string{".rst", ".rest", ".adoc", ".asciidoc", ".asc"}
)

func firstGroups(pattern *regexp.Regexp, text string) []string {
	var found []string
	for _, match := range pattern.FindAllStringSubmatch(text, -1) {
		found = append(found, match[1])
	}
	return found
}

func rstNamedTargets(text string) []string {
	var targets []string
	lines := strings.Split(text, "\n")
	for i, line := range lines {
		match := rstNamedTarget.FindStringSubmatch(strings.TrimRight(line, " \t\r"))
		if match == nil {
			continue
		}
		parts := []string{match[2]}
		for _, next := range lines[i+1:] {
			body := strings.TrimLeft(next, " \t")
			if strings.TrimSpace(body) == "" || len(next)-len(body) <= len(match[1]) {
				break
			}
			parts = append(parts, body)
		}
		targets = append(targets, strings.Join(parts, "\n"))
	}
	return targets
}

func rstLinks(text string) []string {
	targets := rstNamedTargets(text)
	for _, pattern := range rstTargets {
		targets = append(targets, firstGroups(pattern, text)...)
	}
	var links []string
	for _, target := range targets {
		links = append(links, strings.Join(strings.Fields(rstEscape.ReplaceAllString(target, "")), ""))
	}
	for _, file := range firstGroups(rstFiles, text) {
		links = append(links, rstEscape.ReplaceAllString(strings.TrimSpace(file), ""))
	}
	return links
}

func asciidocLinks(text string) []string {
	var links []string
	for _, pattern := range asciidocTargets {
		links = append(links, firstGroups(pattern, text)...)
	}
	media := firstGroups(asciidocMedia, text)
	links = append(links, media...)
	for _, dir := range firstGroups(asciidocImagesDir, text) {
		for _, file := range media {
			links = append(links, strings.TrimSuffix(dir, "/")+"/"+file)
		}
	}
	return links
}

func sourceOf(c *config.Config, page string) string {
	stem := strings.TrimSuffix(page, path.Ext(page))
	for _, ext := range markupExtensions {
		if common.IsFile(c, stem+ext) {
			return stem + ext
		}
	}
	return page
}
