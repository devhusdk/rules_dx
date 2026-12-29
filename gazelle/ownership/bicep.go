package ownership

import (
	"path"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/devhusdk/rules_dx/gazelle/common/broken"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	bicepEcosystem = "bicep"
	bicepRegistry  = "br:"
	bicepPublic    = "br/public:"
	bicepPublicURL = "mcr.microsoft.com/bicep/"
	bicepConfig    = "bicepconfig.json"
)

var bicepLoads = []string{"loadFileAsBase64", "loadJsonContent", "loadTextContent", "loadYamlContent"}

type bicepToken struct {
	word, value string
	text        bool
}

type bicepFile struct{ modules, registry, loads []string }

func readBicep(content []byte) bicepFile {
	var out bicepFile
	tokens, unclosed := bicepTokens(string(content))
	if unclosed {
		broken.Note(content)
	}
	for i, token := range tokens {
		if token.text {
			if name, ok := bicepLocked(token.value); ok {
				out.registry = append(out.registry, name)
			}
			continue
		}
		next := func(n int) bicepToken {
			if i+n < len(tokens) {
				return tokens[i+n]
			}
			return bicepToken{}
		}
		var found bicepToken
		load := false
		switch {
		case (token.word == "module" || token.word == "test") && next(1).word != "" && next(1).word != ":":
			found = next(2)
		case token.word == "using" || token.word == "extends" || token.word == "from":
			found = next(1)
		case slices.Contains(bicepLoads, token.word) && next(1).word == "(":
			found, load = next(2), true
		}
		switch {
		case !found.text || found.value == "" || path.IsAbs(found.value) || strings.Contains(found.value, ":"):
		case load:
			out.loads = append(out.loads, found.value)
		default:
			out.modules = append(out.modules, found.value)
		}
	}
	return out
}

func bicepLocked(value string) (string, bool) {
	rest, ok := strings.CutPrefix(value, bicepPublic)
	if ok {
		rest = bicepPublicURL + rest
	} else if rest, ok = strings.CutPrefix(value, bicepRegistry); !ok {
		return "", false
	}
	host, repository, ok := strings.Cut(rest, "/")
	return bicepRegistry + strings.ToLower(host) + "/" + repository, ok
}

func bicepTokens(text string) (out []bicepToken, unclosed bool) {
	for text != "" {
		first, size := utf8.DecodeRuneInString(text)
		switch {
		case strings.HasPrefix(text, "//"):
			_, text, _ = strings.Cut(text, "\n")
		case strings.HasPrefix(text, "/*"):
			var closed bool
			_, text, closed = strings.Cut(text[2:], "*/")
			unclosed = unclosed || !closed
		case strings.HasPrefix(text, "'''"):
			var value string
			var closed bool
			value, text, closed = strings.Cut(text[3:], "'''")
			unclosed = unclosed || !closed
			out = append(out, bicepToken{value: value, text: true})
		case first == '\'':
			value, plain, rest := bicepString(text[1:])
			out = append(out, bicepToken{value: value, text: plain})
			text = rest
		case unicode.IsSpace(first):
			text = text[size:]
		default:
			end := strings.IndexFunc(text, func(r rune) bool { return r != '_' && !unicode.IsLetter(r) && !unicode.IsDigit(r) })
			switch {
			case end < 0:
				end = len(text)
			case end == 0:
				end = size
			}
			out = append(out, bicepToken{word: text[:end]})
			text = text[end:]
		}
	}
	return out, unclosed
}

func bicepString(text string) (value string, plain bool, rest string) {
	var out strings.Builder
	plain = true
	depth := 0
	for i := 0; i < len(text); i++ {
		switch c := text[i]; {
		case depth > 0 && c == '\'':
			_, _, after := bicepString(text[i+1:])
			i = len(text) - len(after) - 1
		case depth > 0:
			depth += strings.Count(string(c), "{") - strings.Count(string(c), "}")
		case c == '\\' && i+1 < len(text):
			i++
			out.WriteByte(text[i])
		case strings.HasPrefix(text[i:], "${"):
			plain, depth = false, 1
			i++
		case c == '\'' || c == '\n':
			return out.String(), plain, text[i+1:]
		default:
			out.WriteByte(c)
		}
	}
	return out.String(), false, ""
}

func bicepReferences(_ *config.Config, file string, content []byte) []string {
	var out []string
	for _, module := range readBicep(content).modules {
		if found := path.Join(path.Dir(file), module); inRepository(found) {
			out = append(out, found)
		}
	}
	return out
}

func planBicep(args language.GenerateArgs, r *rule.Rule, files []common.SourceFile) {
	var data, locked []string
	for _, file := range files {
		read := readBicep(file.Content)
		locked = append(locked, read.registry...)
		for _, load := range read.loads {
			if found := path.Join(path.Dir(file.Name), load); bicepData(args, found) {
				data = append(data, found)
			}
		}
	}
	slices.Sort(data)
	entries := common.NewEntries(args, map[string]rule.KindInfo{r.Kind(): common.LibraryKindInfo("data")})
	entries.Set(r, "data", slices.Compact(data), common.OwnsFileRef(r.AttrStrings("srcs")))
	common.WhenResolved(r, func(c *config.Config) {
		var labels []string
		for _, name := range locked {
			if found, _ := common.ExternalLabels(c, bicepEcosystem, name); len(found) == 1 {
				labels = append(labels, found[0].String())
			}
		}
		if len(labels) > 0 {
			r.SetAttr("deps", common.UnionStrings(r.AttrStrings("deps"), labels))
		}
	})
}

func bicepData(args language.GenerateArgs, file string) bool {
	if !inRepository(file) || isBicep(file) || path.Base(file) == bicepConfig || !common.IsFile(args.Config, path.Join(args.Rel, file)) {
		return false
	}
	for dir := path.Dir(file); dir != "."; dir = path.Dir(dir) {
		if common.IsPackage(args.Config, path.Join(args.Rel, dir)) {
			return false
		}
	}
	return true
}
