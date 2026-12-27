package common

import (
	"path"
	"slices"
	"strings"

	"github.com/bazelbuild/buildtools/build"
)

func NpmHub(repoRoot, lockRel string) string {
	found := readHubLocks(repoRoot, npmLockTag)
	for _, lock := range found.locks {
		if lock.path == path.Clean(lockRel) {
			if hub, imported := lock.tag.Imported(lock.hub); imported {
				return hub
			}
			if unread := lock.tag.unreadImport(lock.hub); unread != "" {
				addModuleProblems([]lockProblem{{lock.path, unread}})
			}
			return lock.hub
		}
	}
	addModuleProblems(found.problems)
	return HubName("npm")
}

func NpmHubReads(repoRoot, lockRel string) bool {
	found := readHubLocks(repoRoot, npmLockTag)
	return len(found.locks) == 0 || len(found.problems) > 0 || slices.ContainsFunc(found.locks, func(lock hubLock) bool {
		return lock.path == path.Clean(lockRel)
	})
}

func addModuleProblems(problems []lockProblem) {
	for _, problem := range problems {
		Errors.Add(GenerationError{Language: "module", Package: InPackage(""), Message: "module: " + problem.text})
	}
}

func hasStarStar(call *build.CallExpr) bool {
	for _, arg := range call.List {
		if u, ok := arg.(*build.UnaryExpr); ok && u.Op == "**" {
			return true
		}
	}
	return false
}

func stringValue(e build.Expr) (string, bool) {
	s, ok := e.(*build.StringExpr)
	if !ok {
		return "", false
	}
	return s.Value, true
}

func stringArg(call *build.CallExpr, key string) (string, bool) {
	for _, arg := range call.List {
		if assign, ok := arg.(*build.AssignExpr); ok {
			if lhs, lhsOK := assign.LHS.(*build.Ident); lhsOK && lhs.Name == key {
				return stringValue(assign.RHS)
			}
		}
	}
	return "", false
}

func repoRelative(label string) string {
	label = strings.TrimPrefix(strings.TrimPrefix(label, "@@"), "@")
	label = strings.TrimPrefix(label, "//")
	pkg, name, ok := strings.Cut(label, ":")
	if !ok {
		return path.Clean(label)
	}
	return path.Clean(path.Join(pkg, name))
}
