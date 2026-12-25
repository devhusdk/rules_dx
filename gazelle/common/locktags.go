package common

import (
	"errors"
	"fmt"
	"strings"
)

type extensionFile struct {
	Module string
	File   string
}

type lockTag struct {
	Ecosystem  string
	Upstream   []extensionFile
	Class      string
	Hub        string
	DefaultHub string
	Lock       string
	SharedHub  bool
}

var npmLockTag = lockTag{
	Ecosystem:  "npm",
	Upstream:   []extensionFile{{"aspect_rules_js", "//npm:extensions.bzl"}},
	Hub:        "name",
	DefaultHub: HubName("npm"),
	Lock:       "pnpm_lock",
}

func (t lockTag) matches(tag ModuleTag) bool {
	entry := registryEntry(t.Ecosystem)
	class := t.Class
	if class == "" {
		class = entry.Tag
	}
	return tag.Class == class && t.reads(tag.Extension)
}

func (t lockTag) reads(extension ModuleExtension) bool {
	if extension.Unread != "" {
		return true
	}
	entry := registryEntry(t.Ecosystem)
	module, pkg, name := splitLabel(entry.Extension)
	for _, file := range append([]extensionFile{{module, "//" + pkg + ":" + name}}, t.Upstream...) {
		if extension.Module == file.Module && extension.File == file.File {
			return true
		}
	}
	return false
}

type hubLock struct {
	hub  string
	path string
	tag  ModuleTag
}

type lockProblem struct {
	path string
	text string
}

type hubLocks struct {
	locks    []hubLock
	problems []lockProblem
}

func readHubLocks(repoRoot string, shape lockTag) hubLocks {
	type hubKey struct {
		extension ModuleExtension
		hub       string
	}
	var found hubLocks
	problem := func(path, text string) {
		found.problems = append(found.problems, lockProblem{path, text})
	}
	for _, use := range loadModule(repoRoot).unread {
		if shape.reads(use.extension) {
			problem("", use.problem)
		}
	}
	locked := map[hubKey]hubLock{}
	for _, tag := range ModuleTags(repoRoot) {
		if !shape.matches(tag) {
			continue
		}
		label, state := tag.String(shape.Lock)
		if state == TagStringAbsent {
			continue
		}
		if state == TagStringComputed {
			problem("", tag.computed(shape.Lock))
			continue
		}
		file, local := tag.LocalFile(label)
		if !local {
			continue
		}
		if tag.Extension.Unread != "" {
			problem(file, tag.Extension.Unread)
			continue
		}
		hub := ""
		if shape.Hub != "" {
			hub, state = tag.String(shape.Hub)
			if state == TagStringComputed {
				problem(file, tag.computed(shape.Hub))
				continue
			}
			if state == TagStringAbsent {
				hub = shape.DefaultHub
			}
		}
		lock := hubLock{hub: hub, path: file, tag: tag}
		key := hubKey{tag.Extension, hub}
		first, repeated := locked[key]
		if repeated && first.path == lock.path {
			continue
		}
		if repeated && hub != "" && !shape.SharedHub {
			problem(file, fmt.Sprintf("hub %q has two locks, %s (%s) and %s (%s); keep one of them", hub, first.path, first.tag.Position(), lock.path, tag.Position()))
			continue
		}
		locked[key] = lock
		found.locks = append(found.locks, lock)
	}
	return found
}

func (t ModuleTag) computed(key string) string {
	return fmt.Sprintf("%s: cannot read %s of %s.%s, which is not a string literal; write the string there", t.Position(), key, t.Proxy, t.Class)
}

func (l hubLock) source(parser externalParser, abs string) (externalSource, string) {
	src := externalSource{Repo: l.hub, Path: l.path, Tag: &l.tag}
	manifest, err := loadExternal(parser, abs, l.path)
	switch {
	case errors.Is(err, errNoSuchFile):
		return src, fmt.Sprintf("%s: %s.%s names the lock %s, which does not exist", l.tag.Position(), l.tag.Proxy, l.tag.Class, l.path)
	case err != nil:
		return src, fmt.Sprintf("%s: cannot read %s, the lock of %s.%s: %s", l.tag.Position(), l.path, l.tag.Proxy, l.tag.Class, strings.TrimPrefix(err.Error(), l.path+": "))
	}
	src.Manifest = manifest
	return src, ""
}
