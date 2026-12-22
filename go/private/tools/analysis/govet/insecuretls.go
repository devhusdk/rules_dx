package govet

import (
	"go/ast"
	"go/constant"
	"go/types"
	"strings"

	"golang.org/x/tools/go/analysis"
	"golang.org/x/tools/go/types/typeutil"
)

var insecuretls = &analysis.Analyzer{
	Name: "insecuretls",
	Doc:  "report TLS and SSH clients that accept any server",
	Run:  runInsecuretls,
}

func tlsField(info *types.Info, name *ast.Ident) string {
	field, ok := info.Uses[name].(*types.Var)
	if !ok || !field.IsField() || field.Pkg() == nil || field.Pkg().Path() != "crypto/tls" {
		return ""
	}
	return field.Name()
}

func skipsVerify(info *types.Info, target, value ast.Expr) bool {
	name, ok := target.(*ast.Ident)
	if selector, isSelector := target.(*ast.SelectorExpr); isSelector {
		name, ok = selector.Sel, true
	}
	if !ok || tlsField(info, name) != "InsecureSkipVerify" {
		return false
	}
	set := info.Types[value].Value
	return set != nil && set.Kind() == constant.Bool && constant.BoolVal(set)
}

func runInsecuretls(pass *analysis.Pass) (any, error) {
	for _, file := range pass.Files {
		if strings.HasSuffix(pass.Fset.Position(file.Package).Filename, "_test.go") {
			continue
		}
		var unverified []ast.Expr
		verifies := false
		ast.Inspect(file, func(node ast.Node) bool {
			switch found := node.(type) {
			case *ast.Ident:
				field := tlsField(pass.TypesInfo, found)
				verifies = verifies || field == "VerifyConnection" || field == "VerifyPeerCertificate"
			case *ast.KeyValueExpr:
				if skipsVerify(pass.TypesInfo, found.Key, found.Value) {
					unverified = append(unverified, found.Key)
				}
			case *ast.AssignStmt:
				for i, target := range found.Lhs {
					if len(found.Lhs) == len(found.Rhs) && skipsVerify(pass.TypesInfo, target, found.Rhs[i]) {
						unverified = append(unverified, target)
					}
				}
			case *ast.CallExpr:
				if callee := typeutil.StaticCallee(pass.TypesInfo, found); callee != nil && callee.FullName() == "golang.org/x/crypto/ssh.InsecureIgnoreHostKey" {
					pass.Reportf(found.Pos(), "InsecureIgnoreHostKey accepts any SSH server; use ssh.FixedHostKey or the knownhosts package")
				}
			}
			return true
		})
		if verifies {
			continue
		}
		for _, setting := range unverified {
			pass.Reportf(setting.Pos(), "InsecureSkipVerify accepts any certificate, so anyone on the network can read and change the traffic; add a private CA to RootCAs, or check the certificate in VerifyConnection")
		}
	}
	return nil, nil
}
