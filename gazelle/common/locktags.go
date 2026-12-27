package common

import (
	"errors"
	"fmt"
	"slices"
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
	Workspace  string
	Members    func(repoRoot, workspace string) ([]string, error)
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
	return tag.Class == t.class() && t.reads(tag.Extension)
}

func (t lockTag) class() string {
	if t.Class != "" {
		return t.Class
	}
	return registryEntry(t.Ecosystem).Tag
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

func UsesExtension(repoRoot, ecosystem string) bool {
	shape := externalParsers[ecosystem].Tag
	return slices.ContainsFunc(ModuleTags(repoRoot), func(tag ModuleTag) bool {
		return tag.Extension.Unread == "" && shape.reads(tag.Extension)
	})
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
	locks          []hubLock
	problems       []lockProblem
	defaultUnknown string
}

type hubKey struct {
	extension ModuleExtension
	hub       string
}

func (t lockTag) unknownDefaultHub(tags []ModuleTag, locked map[hubKey]hubLock) string {
	if t.DefaultHub == "" {
		return ""
	}
	unlocked := ""
	for _, tag := range tags {
		if tag.Extension.Unread != "" || !t.reads(tag.Extension) {
			continue
		}
		if _, known := locked[hubKey{tag.Extension, t.DefaultHub}]; known {
			continue
		}
		hub, state := tag.String(t.Hub)
		if state == TagStringComputed {
			return tag.computed(t.Hub)
		}
		if state == TagStringRead && hub != t.DefaultHub {
			continue
		}
		fix := fmt.Sprintf("so Gazelle cannot tell which hub to use; set %s in its %s.%s tag", t.Lock, tag.Proxy, t.class())
		if _, state = tag.String(t.Lock); t.matches(tag) && state == TagStringRead {
			return fmt.Sprintf("the lock of the default hub %q (%s) is in another repository, %s to a file of this repository", t.DefaultHub, tag.Position(), fix)
		}
		if unlocked == "" {
			unlocked = fmt.Sprintf("the default hub %q (%s) has no lock, %s", t.DefaultHub, tag.Position(), fix)
		}
	}
	return unlocked
}

func readHubLocks(repoRoot string, shape lockTag) hubLocks {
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
	tags := ModuleTags(repoRoot)
	for _, tag := range tags {
		if !shape.matches(tag) {
			continue
		}
		named := shape.Lock
		label, state := tag.String(named)
		if state == TagStringAbsent && shape.Workspace != "" {
			named = shape.Workspace
			label, state = tag.String(named)
		}
		if state == TagStringAbsent {
			continue
		}
		if state == TagStringComputed {
			problem("", tag.computed(named))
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
		if named == shape.Workspace {
			members, err := shape.Members(repoRoot, file)
			if err != nil {
				problem(file, fmt.Sprintf("%s: cannot read %s, the %s of %s.%s: %s", tag.Position(), file, named, tag.Proxy, tag.Class, err))
			}
			for _, member := range members {
				found.locks = append(found.locks, hubLock{path: member, tag: tag})
			}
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
	found.defaultUnknown = shape.unknownDefaultHub(tags, locked)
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
