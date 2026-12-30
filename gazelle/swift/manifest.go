package swift

import (
	"fmt"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const manifestFile = "Package.swift"

var (
	sourceFolders = []string{"Sources", "Source", "src", "srcs"}
	testFolders   = append([]string{"Tests"}, sourceFolders...)
)

var targetKinds = map[string]string{
	"target":           LibraryKind,
	"executableTarget": BinaryKind,
	"testTarget":       TestKind,
	"macro":            "",
	"plugin":           "",
	"systemLibrary":    "",
	"binaryTarget":     "",
}

type manifestTarget struct {
	name     string
	kind     string
	bare     bool
	computed []string
	path     string
	sources  []string
	exclude  []string
	data     []string
	copied   []string
	copts    []string
	skipped  []string
	on       platforms
}

type packageTargets struct {
	roots    map[string]manifestTarget
	computed []manifestTarget
	mode     string
	name     string
	requires []string
	err      error
}

var targetFolders = &common.ProjectFolders{
	Exts:    SupportedExts,
	IsRoot:  func(c *config.Config, rel string) bool { _, ok := targetAt(c, rel); return ok },
	Outside: func(c *config.Config, rel string) bool { return !inTarget(c, rel) },
}

func inTarget(c *config.Config, rel string) bool {
	_, targets, found := targetsAbove(c, rel)
	if !found {
		return false
	}
	for dir := range common.Ancestors(rel) {
		if target, ok := targets.roots[dir]; ok {
			return target.reaches(below(dir, rel))
		}
	}
	return false
}

func targetAt(c *config.Config, rel string) (manifestTarget, bool) {
	_, targets, _ := targetsAbove(c, rel)
	target, ok := targets.roots[rel]
	return target, ok
}

func targetsAbove(c *config.Config, rel string) (string, packageTargets, bool) {
	dir, found := common.NearestDir(c, rel, manifestFile)
	if !found {
		return "", packageTargets{}, false
	}
	return dir, common.Cached(c, "swiftpm targets", dir, func() packageTargets {
		content, err := common.ReadSource(filepath.Join(c.RepoRoot, filepath.FromSlash(dir), manifestFile))
		if err != nil {
			return packageTargets{err: err}
		}
		declared := ParseManifest(content)
		targets := locateTargets(c, dir, declared)
		targets.mode = languageMode(content, len(declared) > 0)
		targets.name = packageName(content)
		targets.requires = requiredPackages(content)
		return targets
	}), true
}

func locateTargets(c *config.Config, dir string, targets []manifestTarget) packageTargets {
	found := packageTargets{roots: make(map[string]manifestTarget)}
	isDir := func(folder string) bool {
		parent, name := path.Split(path.Join(dir, folder))
		return slices.Contains(common.Folders(c, strings.TrimSuffix(parent, "/")), name)
	}
	folderOf := func(kind string) string {
		folders := sourceFolders
		if kind == TestKind {
			folders = testFolders
		}
		if i := slices.IndexFunc(folders, isDir); i >= 0 {
			return folders[i]
		}
		return folders[0]
	}
	named, tests, unnamed := make(map[string]bool), 0, false
	for _, target := range targets {
		if target.name == "" {
			unnamed = true
			continue
		}
		named[target.name] = true
		if target.kind == TestKind {
			tests++
		}
	}
	for _, target := range targets {
		if target.name == "" || target.kind == "" {
			continue
		}
		if len(target.computed) > 0 {
			found.computed = append(found.computed, target)
			continue
		}
		folder := target.path
		if folder == "" {
			parent := folderOf(target.kind)
			alone := tests == 1
			if target.kind != TestKind {
				alone = len(named)-tests == 1
			}
			folder = path.Join(parent, target.name)
			if !isDir(folder) && alone && !unnamed {
				folder = parent
			}
		}
		root := path.Join(dir, folder)
		if first, shared := found.roots[root]; shared {
			found.err = fmt.Errorf("targets %q and %q share the folder %q, which is not supported: give each target its own path", first.name, target.name, folder)
			return found
		}
		found.roots[root] = target
	}
	if unnamed {
		for _, kind := range []string{LibraryKind, TestKind} {
			parent := folderOf(kind)
			for _, name := range common.Folders(c, path.Join(dir, parent)) {
				root := path.Join(dir, parent, name)
				if _, known := found.roots[root]; !known && !named[name] {
					found.roots[root] = manifestTarget{name: name, kind: kind}
				}
			}
		}
	}
	return found
}

func below(root, rel string) string {
	if root == "" {
		return rel
	}
	return strings.TrimPrefix(strings.TrimPrefix(rel, root), "/")
}

func within(folder, name string) bool {
	return folder == "." || name == folder || strings.HasPrefix(name, folder+"/")
}

func (t manifestTarget) holds(name string) bool {
	inside := func(entry string) bool { return within(path.Clean(entry), name) }
	return !slices.ContainsFunc(t.exclude, inside) && (len(t.sources) == 0 || slices.ContainsFunc(t.sources, inside))
}

func (t manifestTarget) fixtures() []string {
	var folders []string
	for _, entry := range t.exclude {
		if folder := path.Clean(entry); folder != "." && !slices.Contains(t.copied, folder) {
			folders = append(folders, folder)
		}
	}
	return folders
}

func (t manifestTarget) reaches(folder string) bool {
	return folder == "" || t.holds(folder) || !slices.ContainsFunc(t.exclude, func(entry string) bool { return within(path.Clean(entry), folder) }) &&
		slices.ContainsFunc(t.sources, func(entry string) bool { return within(folder, path.Clean(entry)) })
}

type manifestToken struct {
	text    string
	literal bool
	quoted  bool
}

func manifestTokens(s string) []manifestToken {
	var tokens []manifestToken
	for i := 0; i < len(s); {
		switch {
		case strings.HasPrefix(s[i:], "//"):
			end := strings.IndexByte(s[i:], '\n')
			if end < 0 {
				return tokens
			}
			i += end
		case strings.HasPrefix(s[i:], "/*"):
			i = skipBlockComment(s, i)
		case s[i] == '"' || s[i] == '#' && rawStringStart(s, i):
			end := skipString(s, i)
			text := strings.TrimSuffix(strings.TrimPrefix(s[i:end], `"`), `"`)
			tokens = append(tokens, manifestToken{text: text, quoted: true, literal: s[i] == '"' && !strings.ContainsAny(text, "\\\"\n")})
			i = end
		case isIdentifier(rune(s[i])):
			end := i
			for end < len(s) && isIdentifier(rune(s[end])) {
				end++
			}
			tokens = append(tokens, manifestToken{text: s[i:end]})
			i = end
		default:
			if !strings.ContainsRune(" \t\r\n", rune(s[i])) {
				tokens = append(tokens, manifestToken{text: s[i : i+1]})
			}
			i++
		}
	}
	return tokens
}

func (t manifestToken) is(text string) bool { return !t.quoted && t.text == text }

func packageName(content []byte) string {
	tokens := manifestTokens(string(content))
	for i := 0; i+1 < len(tokens); i++ {
		if tokens[i].is("Package") && tokens[i+1].is("(") {
			arguments, _ := callArguments(tokens, i+2)
			name, _ := literalText(arguments["name"])
			return name
		}
	}
	return ""
}

func requiredPackages(content []byte) []string {
	tokens := manifestTokens(string(content))
	var identities []string
	for i := 0; i+2 < len(tokens); i++ {
		if !tokens[i].is(".") || !tokens[i+1].is("package") || !tokens[i+2].is("(") {
			continue
		}
		arguments, end := callArguments(tokens, i+3)
		i = end
		id, _ := literalText(arguments["id"])
		url, _ := literalText(arguments["url"])
		switch {
		case id != "":
			identities = append(identities, strings.ToLower(id))
		case url != "":
			name := path.Base(strings.TrimSuffix(url, "/"))
			identities = append(identities, strings.ToLower(strings.TrimSuffix(name, ".git")))
		}
	}
	slices.Sort(identities)
	return slices.Compact(identities)
}

func unlockedPackages(c *config.Config, rel string) (string, []string) {
	dir, targets, found := targetsAbove(c, rel)
	if !found || dir == "" {
		return dir, nil
	}
	if locked, err := common.FindFile(c, path.Join(dir, common.LockName("swiftpm"))); locked || err != nil {
		return dir, nil
	}
	rootDir, root, found := targetsAbove(c, "")
	if !found || rootDir != "" {
		return dir, nil
	}
	return dir, slices.DeleteFunc(slices.Clone(targets.requires), func(identity string) bool {
		return slices.Contains(root.requires, identity)
	})
}

func ParseManifest(content []byte) []manifestTarget {
	tokens := manifestTokens(string(content))
	var targets []manifestTarget
	byName := make(map[string]int)
	var blocks conditionalBlocks
	for i := 0; i+2 < len(tokens); i++ {
		if tokens[i].is("#") {
			blocks.read(tokens[i+1:])
			continue
		}
		if !tokens[i].is(".") || !tokens[i+2].is("(") || tokens[i+1].quoted {
			continue
		}
		kind, known := targetKinds[tokens[i+1].text]
		if !known {
			continue
		}
		arguments, end := callArguments(tokens, i+3)
		if _, isTarget := arguments["name"]; !isTarget {
			continue
		}
		target := readTarget(kind, arguments)
		target.on = blocks.current()
		i = end
		at, repeated := byName[target.name]
		switch {
		case target.name == "":
			targets = append(targets, target)
		case !repeated:
			byName[target.name] = len(targets)
			targets = append(targets, target)
		case targets[at].bare && !target.bare:
			targets[at] = target
		case targets[at].bare == target.bare:
			targets[at].on = targets[at].on.or(target.on)
		}
	}
	return targets
}

var toolsVersion = regexp.MustCompile(`^//\s*swift-tools-version\s*:\s*(\d+)(?:\.(\d+))?`)

var olderModes = map[string]string{"4": "4", "4_2": "4.2", "4.2": "4.2", "5": "5"}

func languageMode(content []byte, declaresTargets bool) string {
	if mode := olderLanguageMode(content); mode != "" || !declaresTargets {
		return mode
	}
	return "6"
}

func olderLanguageMode(content []byte) string {
	tokens := manifestTokens(string(content))
	for i := 0; i+2 < len(tokens); i++ {
		label := tokens[i].is("swiftLanguageModes") || tokens[i].is("swiftLanguageVersions")
		if label && tokens[i+1].is(":") && !tokens[i+2].is("nil") {
			return highestOlderMode(tokens[i+2:])
		}
	}
	version := toolsVersion.FindSubmatch(content)
	if version == nil {
		return ""
	}
	switch major, minor := string(version[1]), string(version[2]); {
	case major == "4" && (minor == "" || minor == "0" || minor == "1"):
		return "4"
	case major == "4":
		return "4.2"
	case major == "5":
		return "5"
	}
	return ""
}

func highestOlderMode(value []manifestToken) string {
	if !value[0].is("[") {
		return ""
	}
	highest := ""
	for i := 1; i < len(value); i++ {
		token := value[i]
		switch {
		case token.is("]"):
			return highest
		case token.is(",") || token.is(".") || token.is("(") || token.is(")") || token.is("version"):
			continue
		}
		mode, older := olderModes[strings.TrimPrefix(token.text, "v")]
		if !older {
			return ""
		}
		highest = max(highest, mode)
	}
	return ""
}

func callArguments(tokens []manifestToken, start int) (map[string][]manifestToken, int) {
	arguments := make(map[string][]manifestToken)
	label, depth := "", 0
	for i := start; i < len(tokens); i++ {
		token := tokens[i]
		switch {
		case token.is("(") || token.is("[") || token.is("{"):
			depth++
		case token.is(")") || token.is("]") || token.is("}"):
			if depth == 0 {
				return arguments, i
			}
			depth--
		case depth == 0 && token.is(","):
			label = ""
			continue
		case depth == 0 && label == "" && i+1 < len(tokens) && tokens[i+1].is(":"):
			label = token.text
			arguments[label] = nil
			i++
			continue
		}
		if label != "" {
			arguments[label] = append(arguments[label], token)
		}
	}
	return arguments, len(tokens)
}

func readTarget(kind string, arguments map[string][]manifestToken) manifestTarget {
	target := manifestTarget{kind: kind, bare: kind == LibraryKind}
	for label, value := range arguments {
		target.bare = target.bare && (label == "name" || label == "condition")
		known := true
		switch label {
		case "name":
			target.name, _ = literalText(value)
		case "path":
			target.path, known = literalText(value)
			if known && !value[0].is("nil") {
				target.path = path.Clean(target.path)
			}
		case "sources":
			target.sources, known = literalList(value)
		case "exclude":
			var excluded []string
			excluded, known = literalList(value)
			target.exclude = append(target.exclude, excluded...)
		case "resources":
			for i := 0; i+2 < len(value); i++ {
				copied := value[i].is("copy")
				if (copied || value[i].is("process")) && value[i+1].is("(") && value[i+2].literal {
					target.data = append(target.data, path.Clean(value[i+2].text))
					if copied {
						target.copied = append(target.copied, path.Clean(value[i+2].text))
						target.exclude = append(target.exclude, value[i+2].text)
					}
				}
			}
		case "swiftSettings":
			target.copts, target.skipped = readSettings(value)
		}
		if !known {
			target.computed = append(target.computed, label)
		}
	}
	slices.Sort(target.computed)
	return target
}

func literalText(value []manifestToken) (string, bool) {
	if len(value) == 1 && value[0].literal {
		return value[0].text, true
	}
	return "", len(value) == 1 && value[0].is("nil")
}

func literalList(value []manifestToken) ([]string, bool) {
	if len(value) == 1 && value[0].is("nil") {
		return nil, true
	}
	if len(value) < 2 || !value[0].is("[") || !value[len(value)-1].is("]") {
		return nil, false
	}
	var texts []string
	for i, token := range value[1 : len(value)-1] {
		switch {
		case i%2 == 1 && token.is(","):
		case i%2 == 0 && token.literal:
			texts = append(texts, token.text)
		default:
			return nil, false
		}
	}
	return texts, true
}

var settingFlags = map[string]func(string) []string{
	"define":                    func(name string) []string { return []string{"-D" + name} },
	"enableUpcomingFeature":     func(name string) []string { return []string{"-enable-upcoming-feature", name} },
	"enableExperimentalFeature": func(name string) []string { return []string{"-enable-experimental-feature", name} },
}

func readSettings(value []manifestToken) (copts, skipped []string) {
	if len(value) < 2 || !value[0].is("[") || !value[len(value)-1].is("]") {
		return nil, []string{"a computed list"}
	}
	items := value[1 : len(value)-1]
	depth, start := 0, 0
	for i := 0; i <= len(items); i++ {
		if i < len(items) {
			switch {
			case items[i].is("(") || items[i].is("["):
				depth++
			case items[i].is(")") || items[i].is("]"):
				depth--
			}
			if depth != 0 || !items[i].is(",") {
				continue
			}
		}
		if item := items[start:i]; len(item) > 0 {
			if flags, ok := settingFlag(item); ok {
				copts = append(copts, flags...)
			} else {
				skipped = append(skipped, settingName(item))
			}
		}
		start = i + 1
	}
	return copts, skipped
}

func settingFlag(item []manifestToken) ([]string, bool) {
	if len(item) != 5 || !item[0].is(".") || !item[2].is("(") || !item[3].literal || !item[4].is(")") {
		return nil, false
	}
	flags, ok := settingFlags[item[1].text]
	if !ok {
		return nil, false
	}
	return flags(item[3].text), true
}

func settingName(item []manifestToken) string {
	if len(item) > 1 && item[0].is(".") {
		return "." + item[1].text
	}
	return item[0].text
}
