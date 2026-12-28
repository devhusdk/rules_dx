package ownership

import (
	"errors"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/hcl"
)

const (
	terraformEcosystem     = "terraform"
	terraformKind          = "terraform_library"
	terraformRegistry      = "registry.terraform.io"
	terraformBuiltIn       = "terraform"
	terraformProvidersAttr = "providers"
)

var hclGrammar = sync.OnceValue(func() *ts.Language { return hcl.Language() })

type hclBlock struct {
	tree   *treesitter.Tree
	kind   string
	labels []string
	body   *treesitter.Node
}

func hclBlocks(tree *treesitter.Tree, body *treesitter.Node) []hclBlock {
	if body == nil {
		return nil
	}
	var out []hclBlock
	for _, n := range body.Children() {
		if tree.Type(n) != "block" {
			continue
		}
		block := hclBlock{tree: tree, body: tree.FirstChild(n, "body")}
		for _, part := range n.Children() {
			switch text := tree.Text(part); {
			case tree.Type(part) == "identifier" && block.kind == "":
				block.kind = text
			case tree.Type(part) == "identifier" || tree.Type(part) == "string_lit":
				block.labels = append(block.labels, strings.Trim(text, `"`))
			}
		}
		out = append(out, block)
	}
	return out
}

func (b hclBlock) blocks(kind string) []hclBlock {
	return slices.DeleteFunc(hclBlocks(b.tree, b.body), func(inner hclBlock) bool { return inner.kind != kind })
}

func (b hclBlock) attributes() map[string]*treesitter.Node {
	out := make(map[string]*treesitter.Node)
	if b.body == nil {
		return out
	}
	for _, n := range b.body.Children() {
		if b.tree.Type(n) != "attribute" {
			continue
		}
		if name := b.tree.FirstChild(n, "identifier"); name != nil {
			out[b.tree.Text(name)] = b.tree.FirstChild(n, "expression")
		}
	}
	return out
}

func hclString(tree *treesitter.Tree, n *treesitter.Node) (string, bool) {
	if n == nil {
		return "", false
	}
	text := strings.TrimSpace(tree.Text(n))
	inner, opened := strings.CutPrefix(text, `"`)
	inner, closed := strings.CutSuffix(inner, `"`)
	return inner, opened && closed && !strings.ContainsAny(inner, `"$%\`)
}

func hclObject(tree *treesitter.Tree, n *treesitter.Node) map[string]*treesitter.Node {
	if n == nil {
		return nil
	}
	var out map[string]*treesitter.Node
	tree.Walk(n, func(n *treesitter.Node) bool {
		if out != nil || tree.Type(n) != "object" {
			return out == nil
		}
		out = make(map[string]*treesitter.Node)
		for _, elem := range n.Children() {
			if tree.Type(elem) != "object_elem" {
				continue
			}
			var sides []*treesitter.Node
			for _, side := range elem.Children() {
				if tree.Type(side) == "expression" {
					sides = append(sides, side)
				}
			}
			if len(sides) == 2 {
				out[strings.Trim(tree.Text(sides[0]), `"`)] = sides[1]
			}
		}
		return false
	})
	return out
}

func terraformReferences(c *config.Config, file string, content []byte) []string {
	tree := treesitter.Parse(hclGrammar(), content)
	defer tree.Release()
	if tree.Root == nil {
		return nil
	}
	top := hclBlocks(tree, tree.FirstChild(tree.Root, "body"))
	calls := slices.Clone(top)
	for _, block := range top {
		if block.kind == "run" {
			calls = append(calls, block.blocks("module")...)
		}
	}
	dir := path.Dir(file)
	if strings.HasSuffix(file, ".tftest.hcl") && path.Base(dir) == testDir {
		dir = path.Dir(dir)
	}
	var out []string
	for _, call := range calls {
		source, plain := hclString(tree, call.attributes()["source"])
		if call.kind != "module" || !plain || !strings.HasPrefix(source, "./") && !strings.HasPrefix(source, "../") {
			continue
		}
		if module := path.Join(dir, source); inRepository(module) {
			out = append(out, terraformFiles(c, strings.TrimPrefix(module, "."))...)
		}
	}
	return out
}

func isTerraformTest(name string) bool {
	return strings.HasSuffix(name, ".tftest.hcl") || strings.HasSuffix(name, ".tfmock.hcl")
}

func holdsSource(c *config.Config, dir string, isSource func(string) bool) bool {
	entries, err := os.ReadDir(filepath.Join(c.RepoRoot, filepath.FromSlash(dir)))
	if err != nil {
		common.NoteSkipped(languageName, dir, err)
		return false
	}
	return slices.ContainsFunc(entries, func(e fs.DirEntry) bool { return !e.IsDir() && isSource(e.Name()) })
}

func terraformFiles(c *config.Config, dir string) []string {
	var out []string
	err := common.WalkDir(c, dir, func(name string, d fs.DirEntry, err error) error {
		switch {
		case err != nil:
			if !errors.Is(err, fs.ErrNotExist) {
				common.NoteSkipped(languageName, name, err)
			}
		case d.IsDir() && name != dir:
			return fs.SkipDir
		case !d.IsDir() && isTerraform(name):
			out = append(out, name)
		}
		return nil
	})
	if err != nil {
		common.NoteSkipped(languageName, dir, err)
	}
	return out
}

func terraformAddress(source string) string {
	source = strings.ToLower(source)
	if strings.Count(source, "/") == 1 {
		return terraformRegistry + "/" + source
	}
	return source
}

func terraformProviders(files []common.SourceFile) []string {
	sources, needed := make(map[string]string), make(map[string]bool)
	for _, file := range files {
		tree := treesitter.Parse(hclGrammar(), file.Content)
		if tree.Root != nil {
			readProviders(tree, sources, needed)
		}
		tree.Release()
	}
	addresses := make(map[string]bool)
	for name := range needed {
		source, declared := sources[name]
		if !declared {
			if name == terraformBuiltIn {
				continue
			}
			source = "hashicorp/" + name
		}
		addresses[terraformAddress(source)] = true
	}
	return slices.Sorted(maps.Keys(addresses))
}

func readProviders(tree *treesitter.Tree, sources map[string]string, needed map[string]bool) {
	blocks := hclBlocks(tree, tree.FirstChild(tree.Root, "body"))
	for _, block := range slices.Clone(blocks) {
		if block.kind == "check" {
			blocks = append(blocks, block.blocks("data")...)
		}
	}
	for _, block := range blocks {
		switch block.kind {
		case "terraform":
			for _, required := range block.blocks("required_providers") {
				for name, value := range required.attributes() {
					needed[name] = true
					if source, plain := hclString(tree, hclObject(tree, value)["source"]); plain {
						sources[name] = source
					}
				}
			}
		case "provider", "mock_provider":
			if len(block.labels) > 0 {
				needed[block.labels[0]] = true
			}
		case "action", "data", "ephemeral", "resource":
			if chosen := block.attributes()["provider"]; chosen != nil {
				name, _, _ := strings.Cut(strings.Trim(strings.TrimSpace(tree.Text(chosen)), `"`), ".")
				needed[name] = true
			} else if len(block.labels) > 0 {
				name, _, _ := strings.Cut(block.labels[0], "_")
				needed[name] = true
			}
		}
	}
}

func planProviders(args language.GenerateArgs, r *rule.Rule, files []common.SourceFile) {
	entries := common.NewEntries(args, map[string]rule.KindInfo{r.Kind(): common.LibraryKindInfo()})
	existing := common.ExistingRule(args.File, r.Kind(), r.Name())
	owned := r.Name() == terraformEcosystem && (existing == nil || onlyFiles(entries, existing.Attr("srcs")))
	from := label.New(args.Config.RepoName, args.Rel, "")
	needed := terraformProviders(files)
	common.WhenResolved(r, func(c *config.Config) {
		var labels []string
		unsure := make(map[label.Label]bool)
		for _, address := range needed {
			found, _ := common.ExternalLabels(c, terraformEcosystem, address)
			if len(found) == 1 {
				labels = append(labels, found[0].String())
				continue
			}
			for _, candidate := range found {
				unsure[candidate] = true
			}
		}
		hubs := common.ExternalHubs(c, terraformEcosystem)
		slices.Sort(labels)
		entries.Set(r, terraformProvidersAttr, labels, func(entry string, kind common.EntryKind) bool {
			target := common.CanonicalLabel(from, entry)
			return owned && kind == common.LabelEntry && slices.Contains(hubs, target.Repo) && !unsure[target]
		})
	})
}
