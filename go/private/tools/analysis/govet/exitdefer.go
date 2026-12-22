package govet

import (
	"errors"
	"go/ast"
	"go/token"
	"go/types"

	"golang.org/x/tools/go/analysis"
	"golang.org/x/tools/go/analysis/passes/inspect"
	"golang.org/x/tools/go/ast/inspector"
	"golang.org/x/tools/go/types/typeutil"
)

var exitdefer = &analysis.Analyzer{
	Name:     "exitdefer",
	Doc:      "report os.Exit and log.Fatal calls that skip an earlier defer in the same block",
	Requires: []*analysis.Analyzer{inspect.Analyzer},
	Run:      runExitdefer,
}

var endsProcess = map[string]bool{
	"(*log.Logger).Fatal":   true,
	"(*log.Logger).Fatalf":  true,
	"(*log.Logger).Fatalln": true,
	"log.Fatal":             true,
	"log.Fatalf":            true,
	"log.Fatalln":           true,
	"os.Exit":               true,
}

var releasedByExit = map[string]bool{
	"(*os.File).Close":        true,
	"(io.Closer).Close":       true,
	"(*sync.Mutex).Unlock":    true,
	"(*sync.RWMutex).RUnlock": true,
	"(*sync.RWMutex).Unlock":  true,
	"(*sync.WaitGroup).Done":  true,
	"(sync.Locker).Unlock":    true,
	"context.CancelCauseFunc": true,
	"context.CancelFunc":      true,
}

func skippable(info *types.Info, call *ast.CallExpr) bool {
	if literal, ok := ast.Unparen(call.Fun).(*ast.FuncLit); ok {
		harmless := true
		ast.Inspect(literal.Body, func(node ast.Node) bool {
			if inner, isCall := node.(*ast.CallExpr); isCall && !skippable(info, inner) {
				harmless = false
			}
			return harmless
		})
		return harmless
	}
	switch callee := typeutil.Callee(info, call).(type) {
	case *types.Builtin:
		return true
	case *types.Func:
		return releasedByExit[callee.FullName()]
	default:
		return releasedByExit[types.TypeString(info.TypeOf(call.Fun), nil)]
	}
}

func runExitdefer(pass *analysis.Pass) (any, error) {
	syntax, ok := pass.ResultOf[inspect.Analyzer].(*inspector.Inspector)
	if !ok {
		return nil, errors.New("exitdefer: inspect returned no inspector")
	}
	reported := map[token.Pos]bool{}
	for cursor := range syntax.Root().Preorder((*ast.DeferStmt)(nil)) {
		deferred, isDefer := cursor.Node().(*ast.DeferStmt)
		if !isDefer || skippable(pass.TypesInfo, deferred.Call) {
			continue
		}
		visit := func(node inspector.Cursor) bool {
			call, isCall := node.Node().(*ast.CallExpr)
			if !isCall {
				return false
			}
			callee := typeutil.StaticCallee(pass.TypesInfo, call)
			if callee == nil || !endsProcess[callee.FullName()] || reported[call.Pos()] {
				return true
			}
			reported[call.Pos()] = true
			pass.Reportf(call.Pos(), "%s ends the program, so the call deferred on line %d never runs; return first and exit in the caller", callee.FullName(), pass.Fset.Position(deferred.Pos()).Line)
			return true
		}
		for next, more := cursor.NextSibling(); more; next, more = next.NextSibling() {
			next.Inspect([]ast.Node{(*ast.CallExpr)(nil), (*ast.FuncLit)(nil)}, visit)
		}
	}
	return nil, nil
}
