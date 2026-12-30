package cc

import (
	"path"
	"path/filepath"
	"regexp"
	"slices"

	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const testMainName = "cc_test_main"

var (
	runAllTestsRe = regexp.MustCompile(`\bRUN_ALL_TESTS\s*\(`)
	testCaseRe    = regexp.MustCompile(`(?m)^\s*(TEST|TEST_F|TEST_P|TYPED_TEST|TYPED_TEST_P)\s*\(`)
)

func (l lexed) drivesTests() bool {
	return l.main && runAllTestsRe.Match(l.code) && !testCaseRe.Match(l.code)
}

func reachesTestFramework(args language.GenerateArgs, parsed lexCache, src string, content []byte) (bool, error) {
	type pending struct {
		file    string
		content []byte
	}
	queue := []pending{{src, content}}
	seen := map[string]bool{src: true}
	for i := 0; i < len(queue); i++ {
		file := parsed.get(queue[i].content)
		if file.runsTests() {
			return true, nil
		}
		for _, include := range file.quoted {
			header, ok := packageFile(args.Dir, args.Rel, path.Join(path.Dir(queue[i].file), include))
			if !ok {
				header, ok = packageFile(args.Dir, args.Rel, include)
			}
			if !ok || seen[header] || slices.Contains(SupportedSrcExts, path.Ext(header)) {
				continue
			}
			seen[header] = true
			next, err := common.ReadSource(filepath.Join(args.Dir, header))
			if err != nil {
				return false, err
			}
			queue = append(queue, pending{header, next})
		}
	}
	return false, nil
}
