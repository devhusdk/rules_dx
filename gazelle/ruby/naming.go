package ruby

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedExts = []string{".rb"}

var projectFileExts = []string{".gemspec", ".rake", ".ru"}

var projectFileNames = []string{"Gemfile", "Rakefile"}

func isProjectFile(name string) bool {
	return slices.Contains(projectFileNames, path.Base(name)) || common.HasExt(name, projectFileExts)
}

var TestSourceSuffixes = []string{"_spec", "_test"}

var testSourcePrefixes = []string{"spec_", "test_"}

var testSupportStems = []string{"spec_helper", "spec_helpers", "test_helper", "test_helpers"}

const LibraryKind = "ruby_library"

const BinaryKind = "ruby_binary"

const TestKind = "ruby_test"

func IsTestSource(pkg, src string) bool {
	if common.IsTestSource(src, SupportedExts, TestSourceSuffixes) {
		return true
	}
	stem := common.Stem(path.Base(src), SupportedExts)
	prefixed := slices.ContainsFunc(testSourcePrefixes, func(prefix string) bool { return strings.HasPrefix(stem, prefix) })
	return prefixed && !slices.Contains(testSupportStems, stem) && inTestFolder(path.Dir(path.Join(pkg, src)))
}

func inTestFolder(dir string) bool {
	for segment := range strings.SplitSeq(dir, "/") {
		switch segment {
		case "test", "spec":
			return true
		case "lib":
			return false
		}
	}
	return false
}

func isSpec(name string) bool {
	return common.IsTestSource(name, SupportedExts, []string{"_spec"})
}

func DirTargetName(dir string) (string, error) { return common.DirTargetName(dir) }

func ClassIdentity(name string) string { return common.ClassIdentity(name, SupportedExts) }

func LoadPath(pkg, src string) string {
	dir := path.Dir(src)
	stem := common.Stem(path.Base(src), SupportedExts)
	if dir == "." {
		dir = ""
	}
	full := path.Join(pkg, dir)
	segs := strings.Split(full, "/")
	for i, seg := range slices.Backward(segs) {
		if seg == "lib" {
			return path.Join(strings.Join(segs[i+1:], "/"), stem)
		}
	}
	return path.Join(dir, stem)
}

func RelativeKey(pkg, src string) string {
	return "//" + strings.TrimSuffix(path.Join(pkg, src), path.Ext(src))
}
