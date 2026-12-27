package elixir

import (
	"regexp"
	"slices"
	"strings"
)

var plainNumber = regexp.MustCompile(`^[0-9][0-9_]*(\.[0-9][0-9_]*)?$`)

func applicationKeys(toks []token) (env string, extraApps []string) {
	seenEnv, seenExtra := false, false
	inside := false
	for i, t := range toks {
		switch {
		case t.kind == tkIdent && (t.val == "def" || t.val == "defp") && i+1 < len(toks):
			inside = toks[i+1].is(tkIdent, "application")
		case inside && t.is(tkKey, "env") && !seenEnv:
			seenEnv = true
			if term, ok := literalValue(toks, i+1); ok && strings.HasPrefix(term, "[{") {
				env = term
			}
		case inside && t.is(tkKey, "extra_applications") && !seenExtra:
			seenExtra = true
			extraApps = atomList(toks, i+1)
		}
	}
	return env, extraApps
}

func atomList(toks []token, i int) []string {
	if i >= len(toks) || !toks[i].is(tkPunct, "[") {
		return nil
	}
	var names []string
	for i++; i < len(toks) && !toks[i].is(tkPunct, "]"); i++ {
		switch {
		case toks[i].kind == tkAtom && toks[i].val != "elixir":
			names = append(names, toks[i].val)
		case toks[i].kind != tkAtom && !toks[i].is(tkPunct, ","):
			return nil
		}
	}
	slices.Sort(names)
	return slices.Compact(names)
}

func literalValue(toks []token, i int) (string, bool) {
	term, next, ok := literal(toks, i)
	if !ok || next < len(toks) && toks[next].kind == tkPunct && !strings.Contains(",])}", toks[next].val) {
		return "", false
	}
	return term, true
}

func literal(toks []token, i int) (term string, next int, ok bool) {
	if i >= len(toks) {
		return "", i, false
	}
	switch t := toks[i]; {
	case t.kind == tkAtom:
		term, ok = erlangAtom(t.val)
		return term, i + 1, ok
	case t.kind == tkIdent && (t.val == "true" || t.val == "false" || t.val == "nil"):
		term, ok = erlangAtom(t.val)
		return term, i + 1, ok
	case t.kind == tkAlias && !strings.HasPrefix(t.val, moduleKeyword):
		term, ok = erlangAtom("Elixir." + strings.TrimPrefix(t.val, "Elixir."))
		return term, i + 1, ok
	case t.kind == tkNumber && plainNumber.MatchString(t.val):
		return strings.ReplaceAll(t.val, "_", ""), i + 1, true
	case t.is(tkPunct, "-") && i+1 < len(toks) && toks[i+1].kind == tkNumber:
		term, next, ok = literal(toks, i+1)
		return "-" + term, next, ok
	case t.kind == tkString && !t.interp && !strings.ContainsAny(t.val, `\"`):
		if t.charlist {
			return `"` + t.val + `"`, i + 1, true
		}
		return `<<"` + t.val + `"/utf8>>`, i + 1, true
	case t.is(tkPunct, "["):
		return sequence(toks, i+1, "[", "]")
	case t.is(tkPunct, "{"):
		return sequence(toks, i+1, "{", "}")
	}
	return "", i, false
}

func sequence(toks []token, i int, opening, closing string) (string, int, bool) {
	var items []string
	for i < len(toks) {
		if toks[i].is(tkPunct, closing) {
			return opening + strings.Join(items, ",") + closing, i + 1, true
		}
		key, keyed := "", toks[i].kind == tkKey
		if keyed {
			var ok bool
			if key, ok = erlangAtom(toks[i].val); !ok {
				break
			}
			i++
		}
		item, next, ok := literal(toks, i)
		if !ok || next >= len(toks) || !toks[next].is(tkPunct, ",") && !toks[next].is(tkPunct, closing) {
			break
		}
		if keyed {
			item = "{" + key + "," + item + "}"
		}
		items = append(items, item)
		i = next
		if toks[i].is(tkPunct, ",") {
			i++
		}
	}
	return "", i, false
}

func erlangAtom(name string) (string, bool) {
	if strings.ContainsAny(name, `\'`) {
		return "", false
	}
	return "'" + name + "'", true
}
