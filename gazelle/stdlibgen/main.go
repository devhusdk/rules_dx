package main

import (
	"archive/zip"
	"errors"
	"fmt"
	"io"
	"maps"
	"os"
	"path"
	"regexp"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"
)

const sourcesSuffix = "-sources.jar"

var packageClause = regexp.MustCompile(`(?m)^package\s+([\w.]+)`)

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "stdlibgen:", err)
		os.Exit(1)
	}
}

func run(args []string) error {
	if len(args) < 3 {
		return errors.New("usage: stdlibgen <packages|members|beams> <out> <input> [input]")
	}
	mode, out, inputs := args[0], args[1], args[2:]
	names, err := collect(mode, inputs)
	if err != nil {
		return err
	}
	return os.WriteFile(out, []byte(strings.Join(slices.Sorted(maps.Keys(names)), "\n")+"\n"), 0o644)
}

func collect(mode string, inputs []string) (map[string]bool, error) {
	names := make(map[string]bool)
	for _, input := range inputs {
		var err error
		switch {
		case mode == "beams":
			names[strings.TrimSuffix(strings.TrimPrefix(path.Base(input), "Elixir."), ".beam")] = true
		case mode == "packages" && strings.HasSuffix(input, sourcesSuffix):
			err = eachEntry(input, ".kt", sourcePackage(names))
		case mode == "packages":
			err = eachEntry(input, ".class", classPackages(names))
		case mode == "members":
			err = eachEntry(input, ".class", scalaMembers(names))
		default:
			err = fmt.Errorf("unknown mode %q", mode)
		}
		if err != nil {
			return nil, err
		}
	}
	return names, nil
}

func eachEntry(jar, ext string, visit func(*zip.File, string) error) (err error) {
	archive, err := zip.OpenReader(jar)
	if err != nil {
		return err
	}
	defer func() { err = errors.Join(err, archive.Close()) }()
	for _, f := range archive.File {
		name, ok := strings.CutSuffix(f.Name, ext)
		if !ok || strings.HasPrefix(name, "META-INF/") {
			continue
		}
		if failed := visit(f, name); failed != nil {
			return fmt.Errorf("%s: %s: %w", jar, f.Name, failed)
		}
	}
	return nil
}

func contents(f *zip.File) ([]byte, error) {
	r, err := f.Open()
	if err != nil {
		return nil, err
	}
	data, err := io.ReadAll(r)
	return data, errors.Join(err, r.Close())
}

func sourcePackage(into map[string]bool) func(*zip.File, string) error {
	return func(f *zip.File, _ string) error {
		src, err := contents(f)
		if m := packageClause.FindSubmatch(src); m != nil {
			into[string(m[1])] = true
		}
		return err
	}
}

func classPackages(into map[string]bool) func(*zip.File, string) error {
	return func(_ *zip.File, name string) error {
		dir, class, ok := strings.CutLast(name, "/")
		if !ok {
			return nil
		}
		pkg := strings.ReplaceAll(dir, "/", ".")
		into[pkg] = true
		modules, _ := modulePackages(pkg, class)
		for _, module := range modules {
			into[module] = true
		}
		return nil
	}
}

func modulePackages(pkg, class string) (packages []string, whole bool) {
	module, ok := strings.CutSuffix(class, "$")
	if !ok {
		return nil, false
	}
	for segment := range strings.SplitSeq(module, "$") {
		if segment == "package" {
			continue
		}
		if r, _ := utf8.DecodeRuneInString(segment); !unicode.IsLower(r) {
			return packages, false
		}
		pkg += "." + segment
		packages = append(packages, pkg)
	}
	return packages, true
}

func scalaMembers(into map[string]bool) func(*zip.File, string) error {
	return func(f *zip.File, name string) error {
		dir, class, ok := strings.CutLast(name, "/")
		if !ok {
			return nil
		}
		pkg := strings.ReplaceAll(dir, "/", ".")
		if !strings.Contains(class, "$") && class != "package" {
			into[pkg+"."+class] = true
			return nil
		}
		modules, whole := modulePackages(pkg, class)
		predef := pkg == "scala" && class == "Predef$"
		if !whole && !predef {
			return nil
		}
		if len(modules) > 0 {
			pkg = modules[len(modules)-1]
		}
		data, err := contents(f)
		if err != nil {
			return err
		}
		methods, err := methodNames(data)
		if err != nil {
			return err
		}
		for _, method := range methods {
			first, _ := utf8.DecodeRuneInString(method)
			if !strings.ContainsAny(method, "$<") && (!predef || unicode.IsUpper(first)) {
				into[pkg+"."+method] = true
			}
		}
		return nil
	}
}
