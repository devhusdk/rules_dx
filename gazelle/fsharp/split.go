package fsharp

import (
	"fmt"
	"maps"
	"regexp"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const namePattern = "(?:``[^`\\n]+``|[\\p{L}_][\\p{L}\\p{N}_']*)"

var (
	nameRe         = regexp.MustCompile(namePattern)
	accessRe       = regexp.MustCompile(`\b(internal|private)\b`)
	keywordRe      = regexp.MustCompile(`\b(type|and|exception|module|let|use|member|val|new|abstract|extern)\b`)
	namedHeadRe    = regexp.MustCompile(`^\s*(?:(?:rec|mutable|inline)\s+)*(?:` + namePattern + `\s*\.\s*)*(` + namePattern + `)(\s*,[^=\n]*)?`)
	patternHeadRe  = regexp.MustCompile(`^\s*[({\[]([^)}\]]*)`)
	attributesRe   = regexp.MustCompile(`^(?:\s*\[<[^\n]*?>\])*\s*$`)
	typeNameRe     = regexp.MustCompile(`(?m)^[ \t]*(?:\[<[^\n]*?>\]\s*)*(?:type|and)\s+(?:\[<[^\n]*?>\]\s*)*(?:(?:public|internal|private)\s+)?(` + namePattern + `)`)
	memberNameRe   = regexp.MustCompile(`\b(?:member|val|abstract|default|override)\s+(?:(?:val|inline|mutable|public|internal|private)\s+)*(?:` + namePattern + `\s*\.\s*)?(` + namePattern + `)`)
	declaredTypeRe = regexp.MustCompile(`(?m)^[ \t]*(?:\[<[^\n]*?>\]\s*)*(?:type|and|exception|module)\s+(?:\[<[^\n]*?>\]\s*)*(?:(?:public|internal|private)\s+)?(?:rec\s+)?(?:` + namePattern + `\.)*(` + namePattern + `)`)
	bodyEndRe      = regexp.MustCompile(`\b(?:type|and|exception|module|namespace|open|member|static|interface|override|abstract|default|new|val|let|do|inherit|class|struct|end|with)\b`)
	caseRe         = regexp.MustCompile(`\|\s*(?:\[<[^\n]*?>\]\s*)*(` + namePattern + `)`)
	firstCaseRe    = regexp.MustCompile(`=\s*(?:(?:internal|private)\s+)?(` + namePattern + `)\s*(?:of\b|\|)`)
	fieldRe        = regexp.MustCompile(`(` + namePattern + `)\s*:`)
	openedModuleRe = regexp.MustCompile(`\[<[^\n]*?\bAutoOpen(?:Attribute)?\b[^\n]*?>\]\s*(?:\[<[^\n]*?>\]\s*)*module\s+(?:\[<[^\n]*?>\]\s*)*(?:rec\s+)?(internal|private)\b|\bmodule\s+\[<[^\n]*?\bAutoOpen(?:Attribute)?\b[^\n]*?>\]\s*(?:rec\s+)?(internal|private)\b`)
	indexedRe      = regexp.MustCompile(`[\p{L}\p{N}_')\]]\.?\[`)
	autoOpenRe     = regexp.MustCompile(`\bAutoOpen(?:Attribute)?\b`)
)

func plain(name string) string { return strings.Trim(name, "`") }

func allNames(text string) []string {
	var names []string
	for _, found := range nameRe.FindAllString(text, -1) {
		names = append(names, plain(found))
	}
	return names
}

func bodyNames(text string) []string {
	if end := bodyEndRe.FindStringIndex(text); end != nil {
		text = text[:end[0]]
	}
	var names []string
	add := func(re *regexp.Regexp, text string) {
		for _, m := range re.FindAllStringSubmatch(text, -1) {
			names = append(names, plain(m[1]))
		}
	}
	add(firstCaseRe, text)
	add(caseRe, text)
	if at := strings.IndexByte(text, '{'); at >= 0 {
		add(fieldRe, text[at:])
	}
	return names
}

func lastName(re *regexp.Regexp, text string) (names []string, known bool) {
	all := re.FindAllStringSubmatch(text, -1)
	if len(all) == 0 {
		return nil, false
	}
	return []string{plain(all[len(all)-1][1])}, true
}

func hiddenBy(access, before, after string) (names []string, known bool) {
	keyword, between := "", ""
	if all := keywordRe.FindAllStringIndex(before, -1); len(all) > 0 {
		last := all[len(all)-1]
		keyword, between = before[last[0]:last[1]], before[last[1]:]
	}
	ofType := keyword == "type" || keyword == "and"
	head := namedHeadRe.FindStringSubmatch(after)
	named := ""
	if head != nil {
		named = plain(head[1])
	}
	private := access == "private"
	switch {
	case named == "new" || named == "get" || named == "set":
		if private {
			return nil, true
		}
		if named == "new" {
			return lastName(typeNameRe, before)
		}
		return lastName(memberNameRe, before)
	case strings.HasSuffix(strings.TrimSpace(between), "=") && ofType:
		return append(bodyNames("= "+after), named), true
	case private && (!ofType && keyword != "exception" && keyword != "module" || !attributesRe.MatchString(between)):
		return nil, true
	case head == nil && ofType && !attributesRe.MatchString(between):
		return lastName(typeNameRe, before)
	case head != nil && ofType && attributesRe.MatchString(between):
		return append([]string{named}, bodyNames(after)...), true
	case head != nil:
		return append([]string{named}, allNames(head[2])...), true
	}
	if m := patternHeadRe.FindStringSubmatch(after); m != nil {
		if names := allNames(m[1]); len(names) > 0 {
			return names, true
		}
		return []string{strings.TrimSpace(m[1])}, true
	}
	return nil, false
}

func (f sourceFacts) masked() string { return string(common.MaskFSharpStyle(f.content)) }

func (f sourceFacts) hidden() (names []string, known bool) {
	text := f.masked()
	known = true
	for _, m := range openedModuleRe.FindAllStringSubmatch(text, -1) {
		known = known && m[1]+m[2] == "private" && f.hasDecl && !f.decl.namespace
	}
	for _, m := range accessRe.FindAllStringIndex(text, -1) {
		found, clear := hiddenBy(text[m[0]:m[1]], text[:m[0]], text[m[1]:])
		names = append(names, found...)
		known = known && clear
	}
	return names, known
}

func (f sourceFacts) opensItself() bool { return autoOpenRe.MatchString(f.masked()) }

type mentions struct {
	text  string
	names map[string]bool
}

func (f sourceFacts) mentions() mentions {
	text := headerSkipRe.ReplaceAllString(f.masked(), "")
	names := make(map[string]bool)
	for _, found := range append(allNames(text), allNames(strings.Join(f.localOpens(), " "))...) {
		names[found] = true
	}
	if indexedRe.MatchString(text) {
		names["Item"] = true
	}
	return mentions{text: text, names: names}
}

func (m mentions) first(names, declared []string) string {
	for _, name := range names {
		if name == "_" || slices.Contains(declared, name) {
			continue
		}
		operator := name != "" && !nameRe.MatchString(name)
		if m.names[name] || operator && strings.Contains(m.text, name) {
			return name
		}
	}
	return ""
}

func (f sourceFacts) names(pkg string) []string {
	names := ParseReferencedNames(f.content, pkg)
	for _, path := range f.localOpens() {
		names = append(names, localOpenKeys(path, pkg)...)
	}
	return names
}

func checkSplit(main string, sources map[string]common.ParsedSource) error {
	own := sources[main].Facts.(sourceFacts)
	declared := ParseDeclaredNames(own.content)
	used := own.mentions()
	for _, src := range slices.Sorted(maps.Keys(sources)) {
		if sources[src].Main {
			continue
		}
		hidden, known := sources[src].Facts.(sourceFacts).hidden()
		if name := used.first(hidden, declared); name != "" {
			return fmt.Errorf("%s defines main and gets its own %s, which cannot use the internal %s of %s; make %s public, or list the files in a %s you write", main, BinaryKind, name, src, name, BinaryKind)
		}
		if !known {
			return fmt.Errorf("%s defines main and gets its own %s, which cannot use the internal code of %s, and Gazelle cannot tell whether it does; make the code public, or list the files in a %s you write", main, BinaryKind, src, BinaryKind)
		}
	}
	return nil
}

func (f sourceFacts) reachable(src string) []string {
	if !f.hasDecl {
		first, size := utf8.DecodeRuneInString(common.ClassIdentity(src, SupportedExts))
		if size == 0 {
			return nil
		}
		return []string{string(unicode.ToUpper(first)) + common.ClassIdentity(src, SupportedExts)[size:]}
	}
	if !f.decl.namespace {
		return ParseDeclaredNames(f.content)
	}
	text := f.masked()
	var names []string
	for _, m := range declaredTypeRe.FindAllStringSubmatchIndex(text, -1) {
		names = append(names, plain(text[m[2]:m[3]]))
		names = append(names, bodyNames(text[m[3]:])...)
	}
	return names
}

func checkTestSplit(main string, source common.ParsedSource, test string, parsed common.ParsedSource) error {
	own, user := source.Facts.(sourceFacts), parsed.Facts.(sourceFacts)
	if name := user.mentions().first(own.reachable(main), ParseDeclaredNames(user.content)); name != "" {
		return fmt.Errorf("%s defines main and gets its own %s, but the test %s uses its %s; move what the test needs to a file without a main", main, BinaryKind, test, name)
	}
	if own.opensItself() {
		return fmt.Errorf("%s defines main and gets its own %s, and [<AutoOpen>] hides whether the test %s uses it; move what the test needs to a file without a main", main, BinaryKind, test)
	}
	return nil
}
