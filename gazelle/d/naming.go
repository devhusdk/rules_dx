package d

import (
	"fmt"
	"maps"
	"path"
	"regexp"
	"slices"
	"strings"
)

const LibraryKind = "d_library"

var SupportedExts = []string{".d", ".di"}

var identifier = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_]*$`)

func stem(file string) string {
	return strings.TrimSuffix(strings.TrimSuffix(file, ".di"), ".d")
}

func ModuleOf(pkgRel, file, declared string) (string, error) {
	if declared != "" {
		return declared, nil
	}
	s := stem(path.Base(file))
	pkgRel = path.Join(pkgRel, path.Dir(file))
	if pkgRel == "." {
		pkgRel = ""
	}
	if s == "package" {
		if pkgRel == "" {
			return "", fmt.Errorf("%s declares no module and sits at the repo root; add a module declaration", file)
		}
		s = path.Base(pkgRel)
	}
	if !identifier.MatchString(s) {
		return "", fmt.Errorf("%s declares no module and its name %q is not a D identifier; add a module declaration or rename it", file, s)
	}
	return s, nil
}

func ImportRoot(pkgRel, file, declared string) (string, error) {
	module, err := ModuleOf(pkgRel, file, declared)
	if err != nil {
		return "", err
	}
	segs := strings.Split(module, ".")
	below := []string{}
	if sub := path.Dir(file); sub != "." {
		below = strings.Split(sub, "/")
		pkgRel = path.Join(pkgRel, sub)
		file = path.Base(file)
	}
	dirSegs := []string{}
	if pkgRel != "" {
		dirSegs = strings.Split(pkgRel, "/")
	}
	up := len(segs) - 1
	if stem(file) == "package" {
		up = len(segs)
	} else if segs[len(segs)-1] != stem(file) {
		return "", mismatch(module, pkgRel, file)
	}
	if up > len(dirSegs) {
		return "", mismatch(module, pkgRel, file)
	}
	pkgSegs := segs[:len(segs)-1]
	if stem(file) == "package" {
		pkgSegs = segs
	}
	for i, seg := range pkgSegs {
		if dirSegs[len(dirSegs)-len(pkgSegs)+i] != seg {
			return "", mismatch(module, pkgRel, file)
		}
	}
	up -= len(below)
	if up < 0 {
		return strings.Join(below[:-up], "/"), nil
	}
	if up == 0 {
		return ".", nil
	}
	return strings.TrimSuffix(strings.Repeat("../", up), "/"), nil
}

func mismatch(module, pkgRel, file string) error {
	return fmt.Errorf("module %s in %s does not match its path; move the file or fix the module declaration", module, path.Join(pkgRel, file))
}

func PackageRoot(pkgRel string, declared map[string]string, mains map[string]bool) (string, error) {
	files := slices.Sorted(maps.Keys(declared))
	root, rootFile := "", ""
	owners := make(map[string]string)
	for _, f := range files {
		module, err := ModuleOf(pkgRel, f, declared[f])
		if err != nil {
			return "", err
		}
		if other, ok := owners[module]; ok {
			return "", fmt.Errorf("%s and %s both define module %s; keep one of them", other, f, module)
		}
		owners[module] = f
		r, err := ImportRoot(pkgRel, f, declared[f])
		if err != nil && mains[f] {
			continue
		}
		if err != nil {
			return "", err
		}
		if rootFile == "" {
			root, rootFile = r, f
			continue
		}
		if r != root {
			return "", fmt.Errorf("%s needs import root %q but %s needs %q; split the directory so one library has one import root", f, r, rootFile, root)
		}
	}
	if rootFile == "" {
		return ".", nil
	}
	return root, nil
}
