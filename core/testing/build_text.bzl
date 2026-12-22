"""Reads generated BUILD text back into calls, so tests check targets and attributes, not substrings."""

visibility(["//cli/prebuilt", "//core", "//core/tests", "//haskell/tests", "//msix/tests", "//ocaml/tests", "//qt/tests", "//swift/tests"])

_CONSTANTS = {"False": False, "None": None, "True": True}

_PUNCTUATION = "()[]{},:=+"

_WORD = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_"

def _string_end(text, start):
    escaped = False
    for index in range(start + 1, len(text)):
        char = text[index]
        if escaped:
            escaped = False
        elif char == "\\":
            escaped = True
        elif char == '"':
            return index
        elif char == "\n":
            return -1
    return -1

def _word_end(text, start):
    for index in range(start, len(text)):
        if text[index] not in _WORD:
            return index
    return len(text)

def _tokens(text):
    tokens = []
    skip = 0
    for start in range(len(text)):
        if start < skip:
            continue
        char = text[start]
        if char in " \t\r\n":
            continue
        if char == "#":
            end = text.find("\n", start)
            skip = len(text) if end < 0 else end
        elif char in _PUNCTUATION:
            tokens.append(("punct", char))
        elif char == '"':
            end = _string_end(text, start)
            if end < 0:
                return [], "unterminated string at offset {}".format(start)
            tokens.append(("string", json.decode(text[start:end + 1])))
            skip = end + 1
        elif char in _WORD:
            skip = _word_end(text, start)
            tokens.append(("word", text[start:skip]))
        else:
            return [], "unexpected {} at offset {}".format(repr(char), start)
    return tokens, ""

def _attach(stack, calls, value):
    """Adds a finished value to the innermost open call, list or dict; returns an error or ""."""
    if not stack:
        if type(value) != "struct":
            return "a top-level value that is not a call"
        calls.append(value)
        return ""
    frame = stack[-1]
    if frame["separated"] == False:
        return "a missing comma before {}".format(repr(value))
    frame["separated"] = False
    if frame["close"] == "]":
        frame["items"].append(value)
    elif frame["close"] == "}":
        if frame["key"] == None:
            if type(value) != "string":
                return "a dict key that is not a string: {}".format(repr(value))
            frame["key"] = value
            frame["separated"] = None
        elif frame["colon"]:
            frame["items"][frame["key"]] = value
            frame["key"] = None
            frame["colon"] = False
        else:
            return "a dict key without a colon"
    elif frame["keyword"] != None:
        if frame["keyword"] in frame["kwargs"]:
            return "{} passes {} twice".format(frame["kind"], frame["keyword"])
        frame["kwargs"][frame["keyword"]] = value
        frame["keyword"] = None
    elif frame["kwargs"]:
        return "{} passes a positional argument after a keyword".format(frame["kind"])
    else:
        frame["args"].append(value)
    return ""

def _closed(frame):
    if frame["close"] == ")":
        if frame["keyword"] != None:
            return None, "{} ends after {} =".format(frame["kind"], frame["keyword"])
        return struct(args = frame["args"], kind = frame["kind"], kwargs = frame["kwargs"]), ""
    if frame["close"] == "}" and frame["key"] != None:
        return None, "a dict ends after key {}".format(repr(frame["key"]))
    return frame["items"], ""

def _frame(close, **fields):
    return dict(close = close, separated = True, **fields)

def parse_build(text):
    """Returns struct(calls, error) for BUILD text a hub generates.

    calls holds each top-level call as struct(kind, args, kwargs). A value is a string, int, bool, None, list,
    dict, or a call such as select. A concatenation such as srcs = [...] + glob([...]) is a call of kind "+" whose
    args are the operands in order. error names the first construct outside that subset, and calls is then empty.
    """
    tokens, error = _tokens(text)
    if error:
        return struct(calls = [], error = error)
    calls = []
    stack = []
    skip = 0
    for index in range(len(tokens)):
        if index < skip:
            continue
        kind, token = tokens[index]
        following = tokens[index + 1] if index + 1 < len(tokens) else ("", "")
        value = None
        if kind == "string":
            value = token
        elif kind == "word" and following == ("punct", "("):
            stack.append(_frame(")", args = [], keyword = None, kind = token, kwargs = {}))
            skip = index + 2
            continue
        elif kind == "word" and following == ("punct", "=") and stack and stack[-1]["close"] == ")" and stack[-1]["separated"]:
            stack[-1]["keyword"] = token
            skip = index + 2
            continue
        elif kind == "word" and token in _CONSTANTS:
            value = _CONSTANTS[token]
        elif kind == "word" and token.isdigit():
            value = int(token)
        elif token == "[":
            stack.append(_frame("]", items = []))
            continue
        elif token == "{":
            stack.append(_frame("}", colon = False, items = {}, key = None))
            continue
        elif token == "," and stack and stack[-1]["separated"] == False:
            stack[-1]["separated"] = True
            continue
        elif token == ":" and stack and stack[-1]["close"] == "}" and stack[-1]["key"] != None and not stack[-1]["colon"]:
            stack[-1]["colon"] = True
            stack[-1]["separated"] = True
            continue
        elif kind == "punct" and token in ")]}":
            if not stack or stack[-1]["close"] != token:
                return struct(calls = [], error = "an unmatched {}".format(repr(token)))
            value, error = _closed(stack.pop())
            if error:
                return struct(calls = [], error = error)
        else:
            return struct(calls = [], error = "an unexpected {}".format(repr(token)))
        if stack and following == ("punct", "+"):
            if stack[-1]["close"] == "+":
                stack[-1]["items"].append(value)
            else:
                stack.append(_frame("+", items = [value]))
            skip = index + 2
            continue
        if stack and stack[-1]["close"] == "+":
            value = struct(args = stack.pop()["items"] + [value], kind = "+", kwargs = {})
        error = _attach(stack, calls, value)
        if error:
            return struct(calls = [], error = error)
    if stack:
        return struct(calls = [], error = "an unclosed {}".format(repr(stack[-1]["close"])))
    return struct(calls = calls, error = "")

def build_targets(text):
    """Returns {name: struct(kind, args, kwargs)} for the named top-level calls of generated BUILD text.

    Fails when the text does not parse or a name repeats, since every later check would read the wrong target.
    """
    parsed = parse_build(text)
    if parsed.error:
        fail("the generated BUILD text does not parse: " + parsed.error)
    targets = {}
    for call in parsed.calls:
        name = call.kwargs.get("name")
        if name == None:
            continue
        if name in targets:
            fail("the generated BUILD text declares {} twice".format(repr(name)))
        targets[name] = call
    return targets

def build_strings(text):
    """Returns every string the calls of generated BUILD text pass, through lists, dict keys and values, and nested calls such as select.

    Fails when the text does not parse.
    """
    parsed = parse_build(text)
    if parsed.error:
        fail("the generated BUILD text does not parse: " + parsed.error)
    strings = []
    pending = parsed.calls
    for _ in range(len(text)):
        if not pending:
            break
        nested = []
        for value in pending:
            if type(value) == "string":
                strings.append(value)
            elif type(value) == "list":
                nested += value
            elif type(value) == "dict":
                nested += list(value.keys()) + list(value.values())
            elif type(value) == "struct":
                nested += value.args + list(value.kwargs.values())
        pending = nested
    return strings
