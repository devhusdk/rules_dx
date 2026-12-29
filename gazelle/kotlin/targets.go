package kotlin

import (
	"errors"
	"fmt"
	"io/fs"
	"log"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazelbuild/bazel-gazelle/config"
)

var (
	nonJVMTargets  = []string{"androidNative", "ios", "js", "linux", "macos", "mingw", "tvos", "wasm", "watchos"}
	targetNeutrals = []string{"applyDefaultHierarchyTemplate", "applyHierarchyTemplate", "compilerOptions", "explicitApi", "jvmToolchain", "sourceSets"}
)

func inJVMlessModule(c *config.Config, rel string) bool {
	dirs := strings.Split(rel, "/")
	at := slices.Index(dirs, "src")
	if at < 0 || at == len(dirs)-1 {
		return false
	}
	module := path.Join(dirs[:at]...)
	targets := common.Cached(c, "kotlinjvmless", module, func() []string {
		found := declaredTargets(c, module)
		if len(found) == 0 || slices.ContainsFunc(common.Folders(c, path.Join(module, "src")), runsOnJVM) {
			return nil
		}
		common.NoteSkipped(languageName, path.Join(module, "src"), fmt.Errorf("%s declares only targets that do not run on the JVM (%s)", gradleKotlinScript, strings.Join(found, ", ")))
		return found
	})
	return len(targets) > 0
}

func runsOnJVM(set string) bool {
	return set == "main" || set == "test" || strings.HasPrefix(set, "jvm") || strings.HasPrefix(set, "android") && !unbuilt(set)
}

func declaredTargets(c *config.Config, module string) []string {
	script := path.Join(module, gradleKotlinScript)
	content, err := os.ReadFile(filepath.Join(c.RepoRoot, filepath.FromSlash(script)))
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	if err != nil {
		log.Fatalf("kotlin: read %s: %v", script, err)
	}
	return nonJVMOnly(content)
}

func nonJVMOnly(script []byte) []string {
	tree := treesitter.Parse(grammar(), script)
	defer tree.Release()
	if tree.Root == nil {
		return nil
	}
	var targets []string
	for _, statement := range tree.Root.Children() {
		if callee(tree, statement) != "kotlin" {
			continue
		}
		for _, inner := range blockStatements(tree, statement) {
			switch name := callee(tree, inner); {
			case nonJVMTarget(name):
				targets = append(targets, name)
			case slices.Contains(targetNeutrals, name) || strings.HasSuffix(tree.Type(inner), "comment"):
			default:
				return nil
			}
		}
	}
	return targets
}

func nonJVMTarget(name string) bool {
	return slices.ContainsFunc(nonJVMTargets, func(prefix string) bool {
		rest, ok := strings.CutPrefix(name, prefix)
		return ok && (rest == "" || !common.StartsLower(rest))
	})
}

func callee(tree *treesitter.Tree, n *treesitter.Node) string {
	switch tree.Type(n) {
	case "prefix_expression":
		if call := tree.FirstChild(n, "call_expression"); call != nil {
			return callee(tree, call)
		}
	case "assignment":
		if target := tree.FirstChild(n, "directly_assignable_expression"); target != nil {
			return tree.Text(target)
		}
	case "call_expression":
		if name := tree.FirstChild(n, "simple_identifier"); name != nil {
			return tree.Text(name)
		}
		if inner := tree.FirstChild(n, "call_expression"); inner != nil {
			return callee(tree, inner)
		}
	}
	return ""
}

func blockStatements(tree *treesitter.Tree, call *treesitter.Node) []*treesitter.Node {
	n := call
	for _, kind := range []string{"call_suffix", "annotated_lambda", "lambda_literal", "statements"} {
		if n = tree.FirstChild(n, kind); n == nil {
			return nil
		}
	}
	return n.Children()
}
