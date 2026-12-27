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
		regexp.MustCompile(`(?m)^[ \t]*(?:\.\. )?__:?\s+(\S+)`),
		regexp.MustCompile(`(?m)^[ \t]*\.\. _.*?:\s+(\S+)`),
		regexp.MustCompile(`(?m)^[ \t]*\.\. .*\b(?:figure|image|include|literalinclude)::[ \t]+(.+?)[ \t]*$`),
		regexp.MustCompile(`(?m)^[ \t]*:target:[ \t]+(\S+)`),
	}
	rstEscape = regexp.MustCompile(`\\\s?`)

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

func rstLinks(text string) []string {
	var links []string
	for _, pattern := range rstTargets {
		for _, link := range firstGroups(pattern, text) {
			links = append(links, rstEscape.ReplaceAllString(strings.TrimSpace(link), ""))
		}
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
