/* Package unit provides the shared analysis unit driver. */
package unit

import (
	"bytes"
	"context"
	"encoding/binary"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"go/build"
	"go/parser"
	"go/token"
	"go/types"
	"io"
	"log"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"sort"
	"strings"

	"golang.org/x/tools/go/analysis"
	"golang.org/x/tools/go/analysis/unitchecker"
	"golang.org/x/tools/go/gcexportdata"
)

const ChildEnv = "DX_UNIT_CHILD"

type Config struct {
	ImportMap   map[string]string
	PackageFile map[string]string
	Standard    map[string]bool
	PackageVetx map[string]string
	ID          string
	ImportPath  string
	StdlibDir   string
	GoVersion   string
	GOOS        string
	GOARCH      string
	CgoGoSrcs   string
	VetxOutput  string
	GoFiles     []string
	OwnedFiles  []string
	Tags        []string
	Cgo         bool
	VetxOnly    bool
}

type checkerConfig struct {
	ImportMap   map[string]string
	PackageFile map[string]string
	Standard    map[string]bool
	PackageVetx map[string]string
	ID          string
	Compiler    string
	ImportPath  string
	GoVersion   string
	VetxOutput  string
	Stdout      string
	GoFiles     []string
	VetxOnly    bool
}

type childPayload struct {
	GOOS   string
	GOARCH string
	Extra  []string
}

type diagnostic struct {
	Posn    string `json:"posn"`
	End     string `json:"end,omitempty"`
	Message string `json:"message"`
}

type failure struct {
	Error string `json:"error"`
}

const TypecheckRule = "typecheck"

var (
	compilerLine = regexp.MustCompile(`^(.+?:[0-9]+:[0-9]+): (.+)$`)
	moreErrors   = regexp.MustCompile(`^\(and [0-9]+ more errors\)$`)
)

func compilerDiagnostics(stderr string) (json.RawMessage, bool) {
	var list []diagnostic
	for line := range strings.SplitSeq(stderr, "\n") {
		line = strings.TrimSpace(line)
		if line == "" || moreErrors.MatchString(line) {
			continue
		}
		m := compilerLine.FindStringSubmatch(line)
		if m == nil || strings.HasPrefix(m[2], "could not import ") {
			return nil, false
		}
		list = append(list, diagnostic{Posn: m[1], Message: m[2]})
	}
	if len(list) == 0 {
		return nil, false
	}
	raw, err := json.Marshal(list)
	return raw, err == nil
}

func MatchedFiles(cfg *Config) ([]string, error) {
	ctxt := build.Default
	ctxt.GOOS = cfg.GOOS
	ctxt.GOARCH = cfg.GOARCH
	ctxt.BuildTags = cfg.Tags
	ctxt.CgoEnabled = cfg.Cgo
	ctxt.UseAllFiles = false
	var files []string
	for _, path := range cfg.GoFiles {
		ok, err := ctxt.MatchFile(filepath.Dir(path), filepath.Base(path))
		if err != nil {
			return nil, err
		}
		if ok {
			files = append(files, path)
		}
	}
	return files, nil
}

func importsC(path string) (bool, error) {
	f, err := parser.ParseFile(token.NewFileSet(), path, nil, parser.ImportsOnly)
	if err != nil {
		return false, err
	}
	for _, spec := range f.Imports {
		if strings.Trim(spec.Path.Value, "\"`") == "C" {
			return true, nil
		}
	}
	return false, nil
}

var lineDirective = regexp.MustCompile(`(//line |/\*line )([^:\n*][^:\n]*):`)

func cgoProcessed(files []string, src, dst, root string) ([]string, error) {
	if src == "" {
		return files, nil
	}
	var kept []string
	for _, path := range files {
		cgo, err := importsC(path)
		if err != nil {
			return nil, err
		}
		if !cgo {
			kept = append(kept, path)
		}
	}
	entries, err := os.ReadDir(src)
	if err != nil {
		return nil, err
	}
	for _, entry := range entries {
		if entry.IsDir() || !strings.HasSuffix(entry.Name(), ".go") {
			continue
		}
		data, readErr := os.ReadFile(filepath.Join(src, entry.Name()))
		if readErr != nil {
			return nil, readErr
		}
		data = lineDirective.ReplaceAllFunc(data, func(m []byte) []byte {
			parts := lineDirective.FindSubmatch(m)
			name := string(parts[2])
			if filepath.IsAbs(name) {
				return m
			}
			return []byte(string(parts[1]) + filepath.Join(root, name) + ":")
		})
		out := filepath.Join(dst, entry.Name())
		if err = os.WriteFile(out, data, 0o644); err != nil {
			return nil, err
		}
		kept = append(kept, out)
	}
	return kept, nil
}

// relative also turns separators to slashes: cgo line directives are joined
// with the host separator, while OwnedFiles are Bazel exec paths.
func relative(posn, root string) string {
	if root == "" {
		return posn
	}
	return filepath.ToSlash(strings.TrimPrefix(posn, root+string(filepath.Separator)))
}

func fileOf(posn string) string {
	for range 2 {
		i := strings.LastIndex(posn, ":")
		if i < 0 {
			return posn
		}
		posn = posn[:i]
	}
	return posn
}

func filterOwned(tree map[string]map[string]json.RawMessage, owned []string, root string) map[string]map[string]json.RawMessage {
	if len(owned) == 0 && root == "" {
		return tree
	}
	set := map[string]bool{}
	for _, path := range owned {
		set[filepath.ToSlash(path)] = true
	}
	for id, byAnalyzer := range tree {
		for name, raw := range byAnalyzer {
			var list []diagnostic
			if err := json.Unmarshal(raw, &list); err != nil {
				continue
			}
			kept := []diagnostic{}
			for _, d := range list {
				d.Posn = relative(d.Posn, root)
				d.End = relative(d.End, root)
				if len(owned) == 0 || set[filepath.ToSlash(fileOf(d.Posn))] {
					kept = append(kept, d)
				}
			}
			if len(kept) == 0 {
				delete(byAnalyzer, name)
				continue
			}
			encoded, err := json.Marshal(kept)
			if err != nil {
				continue
			}
			byAnalyzer[name] = encoded
		}
		tree[id] = byAnalyzer
	}
	return tree
}

func emit(out string, stdout io.Writer, cfg *Config, tree map[string]map[string]json.RawMessage) error {
	if tree == nil {
		tree = map[string]map[string]json.RawMessage{}
	}
	if _, ok := tree[cfg.ImportPath]; !ok {
		tree[cfg.ImportPath] = map[string]json.RawMessage{}
	}
	encoded, err := json.Marshal(tree)
	if err != nil {
		return err
	}
	encoded = append(encoded, '\n')
	if out == "" {
		_, err = stdout.Write(encoded)
		return err
	}
	return os.WriteFile(out, encoded, 0o644)
}

func emitError(out string, stdout io.Writer, cfg *Config, tool, msg string) error {
	raw, err := json.Marshal(failure{Error: strings.TrimSpace(msg)})
	if err != nil {
		return err
	}
	return emit(out, stdout, cfg, map[string]map[string]json.RawMessage{cfg.ImportPath: {tool: raw}})
}

const vetxMagic = "vetx"

func packageImports(files []string) ([]string, error) {
	seen := map[string]bool{}
	fset := token.NewFileSet()
	for _, name := range files {
		f, err := parser.ParseFile(fset, name, nil, parser.ImportsOnly)
		if err != nil {
			return nil, err
		}
		for _, spec := range f.Imports {
			path := strings.Trim(spec.Path.Value, "\"`")
			if path != "C" && path != "unsafe" {
				seen[path] = true
			}
		}
	}
	paths := make([]string, 0, len(seen))
	for path := range seen {
		paths = append(paths, path)
	}
	sort.Strings(paths)
	return paths, nil
}

func exportFile(cfg *Config, resolved string) string {
	if file, ok := cfg.PackageFile[resolved]; ok {
		return file
	}
	if cfg.StdlibDir == "" {
		return ""
	}
	file := filepath.Join(cfg.StdlibDir, filepath.FromSlash(resolved)+".a")
	if _, err := os.Stat(file); err != nil {
		return ""
	}
	return file
}

func writeVetx(fset *token.FileSet, imported map[string]*types.Package, export, resolved, out string) (retErr error) {
	file, err := os.Open(export)
	if err != nil {
		return err
	}
	defer func() {
		if closeErr := file.Close(); closeErr != nil && retErr == nil {
			retErr = closeErr
		}
	}()
	reader, err := gcexportdata.NewReader(file)
	if err != nil {
		return err
	}
	pkg, err := gcexportdata.Read(reader, fset, imported, resolved)
	if err != nil {
		return err
	}
	var exported bytes.Buffer
	if err = gcexportdata.Write(&exported, fset, pkg); err != nil {
		return err
	}
	var buf bytes.Buffer
	buf.WriteString(vetxMagic)
	buf.Write(make([]byte, 8))
	buf.Write(exported.Bytes())
	data := buf.Bytes()
	binary.LittleEndian.PutUint32(data[4:8], uint32(len(data)-12))
	return os.WriteFile(out, data, 0o644)
}

func vetxForImports(cfg *Config, files []string, dir string) (map[string]string, map[string]string, error) {
	paths, err := packageImports(files)
	if err != nil {
		return nil, nil, err
	}
	vetx := map[string]string{}
	maps.Copy(vetx, cfg.PackageVetx)
	importMap := map[string]string{"unsafe": "unsafe"}
	maps.Copy(importMap, cfg.ImportMap)
	fset := token.NewFileSet()
	imported := map[string]*types.Package{}
	for i, path := range paths {
		resolved, ok := importMap[path]
		if !ok {
			resolved = path
			importMap[path] = path
		}
		if _, exported := vetx[resolved]; exported {
			continue
		}
		export := exportFile(cfg, resolved)
		if export == "" {
			continue
		}
		out := filepath.Join(dir, fmt.Sprintf("%d.vetx", i))
		if err = writeVetx(fset, imported, export, resolved, out); err != nil {
			return nil, nil, fmt.Errorf("export data of %s: %w", resolved, err)
		}
		vetx[resolved] = out
	}
	return vetx, importMap, nil
}

func touch(path string) error {
	if path == "" {
		return nil
	}
	if _, err := os.Stat(path); err == nil {
		return nil
	}
	return os.WriteFile(path, nil, 0o644)
}

type Tree = map[string]map[string]json.RawMessage

type Options struct {
	Configure func(extra []string) error
	Select    func(extra []string) []*analysis.Analyzer
	Filter    func(cfg *Config, tree Tree) Tree
}

func runChild(analyzers []*analysis.Analyzer, opts Options) {
	var payload childPayload
	if err := json.Unmarshal([]byte(os.Getenv(ChildEnv)), &payload); err != nil {
		fmt.Fprintln(os.Stderr, "bad child payload:", err)
		os.Exit(2)
	}
	build.Default.GOOS = payload.GOOS
	build.Default.GOARCH = payload.GOARCH
	if opts.Configure != nil {
		if err := opts.Configure(payload.Extra); err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(2)
		}
	}
	if opts.Select != nil {
		analyzers = opts.Select(payload.Extra)
	}
	unitchecker.Main(analyzers...)
}

func run(tool string, analyzers []*analysis.Analyzer, opts Options, args []string, stdout, stderr io.Writer) (int, error) {
	flags := flag.NewFlagSet(tool, flag.ContinueOnError)
	flags.SetOutput(stderr)
	out := flags.String("out", "", "write the JSON report to this file")
	if err := flags.Parse(args); err != nil {
		return 2, nil
	}
	if flags.NArg() < 1 {
		return 2, errors.New("usage: " + tool + " [-out FILE] CONFIG [DRIVER FLAGS]")
	}
	extra := flags.Args()[1:]
	raw, err := os.ReadFile(flags.Arg(0))
	if err != nil {
		return 1, err
	}
	var cfg Config
	if err = json.Unmarshal(raw, &cfg); err != nil {
		return 1, fmt.Errorf("parse config: %w", err)
	}
	if cfg.ImportPath == "" {
		return 1, errors.New("config has no ImportPath")
	}
	if opts.Configure != nil {
		if err = opts.Configure(extra); err != nil {
			return 1, err
		}
	}
	dir, err := os.MkdirTemp("", "dx-unit-*")
	if err != nil {
		return 1, err
	}
	defer func() {
		if removeErr := os.RemoveAll(dir); removeErr != nil {
			log.New(stderr, "", 0).Println(tool+":", removeErr)
		}
	}()
	root := ""
	if cfg.CgoGoSrcs != "" {
		if root, err = os.Getwd(); err != nil {
			return 1, err
		}
	}
	files, err := MatchedFiles(&cfg)
	if err == nil {
		files, err = cgoProcessed(files, cfg.CgoGoSrcs, dir, root)
	}
	if err != nil {
		return 1, emitError(*out, stdout, &cfg, tool, err.Error())
	}
	if err = touch(cfg.VetxOutput); err != nil {
		return 1, err
	}
	if len(files) == 0 {
		return 0, emit(*out, stdout, &cfg, nil)
	}
	id := cfg.ID
	if id == "" {
		id = cfg.ImportPath
	}
	internal, external := splitExternal(files)
	merged := map[string]json.RawMessage{}
	passes := []pass{{id: id, importPath: cfg.ImportPath, files: internal, vetxOnly: cfg.VetxOnly, vetxOutput: cfg.VetxOutput}}
	if len(external) > 0 && !cfg.VetxOnly {
		passes = append(passes, pass{id: id + "_test", importPath: cfg.ImportPath + "_test", files: external})
	}
	for i, p := range passes {
		if len(p.files) == 0 {
			continue
		}
		passDir := filepath.Join(dir, fmt.Sprint(i))
		if err = os.Mkdir(passDir, 0o755); err != nil {
			return 1, err
		}
		byAnalyzer, msg, passErr := analyze(&cfg, p, extra, passDir)
		if passErr != nil {
			return 1, passErr
		}
		if msg != "" {
			return 0, emitError(*out, stdout, &cfg, tool, msg)
		}
		merged = mergeDiagnostics(merged, byAnalyzer)
	}
	owned := filterOwned(map[string]map[string]json.RawMessage{cfg.ImportPath: merged}, cfg.OwnedFiles, root)
	if opts.Filter != nil {
		owned = opts.Filter(&cfg, owned)
	}
	return 0, emit(*out, stdout, &cfg, owned)
}

type pass struct {
	id         string
	importPath string
	vetxOutput string
	files      []string
	vetxOnly   bool
}

func splitExternal(files []string) ([]string, []string) {
	var internal, external []string
	fset := token.NewFileSet()
	for _, path := range files {
		if strings.HasSuffix(path, "_test.go") {
			f, err := parser.ParseFile(fset, path, nil, parser.PackageClauseOnly)
			if err == nil && strings.HasSuffix(f.Name.Name, "_test") {
				external = append(external, path)
				continue
			}
		}
		internal = append(internal, path)
	}
	return internal, external
}

func analyze(cfg *Config, p pass, extra []string, dir string) (map[string]json.RawMessage, string, error) {
	report := filepath.Join(dir, "report.json")
	vetx, importMap, err := vetxForImports(cfg, p.files, dir)
	if err != nil {
		return nil, err.Error(), nil
	}
	inner := checkerConfig{
		ID: p.id, Compiler: "gc", ImportPath: p.importPath, GoVersion: cfg.GoVersion,
		GoFiles: p.files, ImportMap: importMap, PackageFile: cfg.PackageFile,
		Standard: cfg.Standard, PackageVetx: vetx, VetxOnly: p.vetxOnly,
		VetxOutput: p.vetxOutput, Stdout: report,
	}
	encoded, err := json.Marshal(inner)
	if err != nil {
		return nil, "", err
	}
	cfgPath := filepath.Join(dir, "unit.cfg")
	if err = os.WriteFile(cfgPath, encoded, 0o644); err != nil {
		return nil, "", err
	}
	payload, err := json.Marshal(childPayload{Extra: extra, GOOS: cfg.GOOS, GOARCH: cfg.GOARCH})
	if err != nil {
		return nil, "", err
	}
	exe, err := os.Executable()
	if err != nil {
		return nil, "", err
	}
	var errBuf bytes.Buffer
	cmd := exec.CommandContext(context.Background(), exe, "-json", cfgPath)
	cmd.Args[0] = os.Args[0]
	cmd.Env = append(os.Environ(), ChildEnv+"="+string(payload))
	cmd.Stderr = &errBuf
	if err = cmd.Run(); err != nil {
		msg := errBuf.String()
		if strings.TrimSpace(msg) == "" {
			msg = err.Error()
		}
		if diags, ok := compilerDiagnostics(msg); ok {
			return map[string]json.RawMessage{TypecheckRule: diags}, "", nil
		}
		return nil, msg, nil
	}
	data, err := os.ReadFile(report)
	if err != nil || len(bytes.TrimSpace(data)) == 0 {
		if p.vetxOnly {
			return nil, "", nil
		}
		return nil, "", fmt.Errorf("analysis produced no report: %s", strings.TrimSpace(errBuf.String()))
	}
	var tree map[string]map[string]json.RawMessage
	if err = json.Unmarshal(data, &tree); err != nil {
		return nil, "", fmt.Errorf("unreadable report: %w", err)
	}
	var merged map[string]json.RawMessage
	for _, byAnalyzer := range tree {
		merged = mergeTools(merged, byAnalyzer)
	}
	return merged, "", nil
}

func mergeDiagnostics(dst, src map[string]json.RawMessage) map[string]json.RawMessage {
	for name, raw := range src {
		prev, ok := dst[name]
		if !ok {
			dst[name] = raw
			continue
		}
		var a, b []json.RawMessage
		if json.Unmarshal(raw, &b) != nil {
			dst[name] = raw
			continue
		}
		if json.Unmarshal(prev, &a) != nil {
			continue
		}
		joined, err := json.Marshal(append(a, b...))
		if err != nil {
			continue
		}
		dst[name] = joined
	}
	return dst
}

func mergeTools(dst, src map[string]json.RawMessage) map[string]json.RawMessage {
	if dst == nil {
		dst = map[string]json.RawMessage{}
	}
	names := make([]string, 0, len(src))
	for name := range src {
		names = append(names, name)
	}
	sort.Strings(names)
	for _, name := range names {
		dst[name] = src[name]
	}
	return dst
}

func Main(tool string, analyzers []*analysis.Analyzer, configure func([]string) error, args []string, stdout, stderr io.Writer) int {
	return Run(tool, analyzers, Options{Configure: configure}, args, stdout, stderr)
}

func Run(tool string, analyzers []*analysis.Analyzer, opts Options, args []string, stdout, stderr io.Writer) int {
	if os.Getenv(ChildEnv) != "" {
		runChild(analyzers, opts)
		return 0
	}
	code, err := run(tool, analyzers, opts, args, stdout, stderr)
	if err != nil {
		log.New(stderr, "", 0).Println(tool+":", err)
		if code == 0 {
			code = 1
		}
	}
	return code
}
