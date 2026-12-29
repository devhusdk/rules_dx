package common

import (
	"encoding/xml"
	"errors"
	"fmt"
	"io"
	"slices"
	"strconv"
	"strings"

	"github.com/bazelbuild/buildtools/build"
)

const AndroidNS = "http://schemas.android.com/apk/res/android"

type AndroidManifest struct {
	Package     string
	MinSDK      int
	TargetSDK   int
	Permissions []string
}

func ParseAndroidManifest(content []byte) (AndroidManifest, error) {
	var m AndroidManifest
	dec := NewXMLDecoder(content)
	depth := 0
	sawRoot := false
	sawSDK := false
	for {
		tok, err := dec.Token()
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			return AndroidManifest{}, fmt.Errorf("malformed manifest: %v", err)
		}
		switch t := tok.(type) {
		case xml.StartElement:
			depth++
			if depth == 1 {
				if t.Name.Local != "manifest" {
					return AndroidManifest{}, fmt.Errorf("root element is <%s>, want <manifest>", t.Name.Local)
				}
				sawRoot = true
				for _, a := range t.Attr {
					if a.Name.Space == "" && a.Name.Local == "package" {
						m.Package = strings.TrimSpace(a.Value)
					}
				}
				continue
			}
			if depth != 2 {
				continue
			}
			switch t.Name.Local {
			case "uses-sdk":
				if sawSDK {
					return AndroidManifest{}, errors.New("more than one <uses-sdk>")
				}
				sawSDK = true
				for _, a := range t.Attr {
					if a.Name.Space != AndroidNS {
						continue
					}
					var dst *int
					switch a.Name.Local {
					case "minSdkVersion":
						dst = &m.MinSDK
					case "targetSdkVersion":
						dst = &m.TargetSDK
					default:
						continue
					}
					n, atoiErr := strconv.Atoi(strings.TrimSpace(a.Value))
					if atoiErr != nil {
						return AndroidManifest{}, fmt.Errorf("android:%s %q is not an integer", a.Name.Local, a.Value)
					}
					*dst = n
				}
			case "uses-permission":
				for _, a := range t.Attr {
					if a.Name.Space == AndroidNS && a.Name.Local == "name" {
						m.Permissions = append(m.Permissions, a.Value)
					}
				}
			}
		case xml.EndElement:
			depth--
		}
	}
	if !sawRoot {
		return AndroidManifest{}, errors.New("no <manifest> root element")
	}
	return m, nil
}

const (
	OSConstraint         = "@platforms//os:"
	AndroidPlatform      = OSConstraint + "android"
	AnyPlatform          = "//conditions:default"
	IncompatiblePlatform = "@platforms//:incompatible"
)

func GeneratedAndroidAttr(attr string, value build.Expr) bool {
	var known []string
	switch attr {
	case "target_compatible_with":
		known = []string{AndroidPlatform}
	case "linkopts":
		known = []string{AndroidPlatform, AnyPlatform, "-landroid", "-llog"}
	default:
		return false
	}
	generated := true
	build.Walk(value, func(e build.Expr, _ []build.Expr) {
		switch e := e.(type) {
		case *build.StringExpr:
			generated = generated && slices.Contains(known, e.Value)
		case *build.Ident:
			generated = generated && attr == "linkopts" && e.Name == "select"
		case *build.ListExpr, *build.CallExpr, *build.DictExpr, *build.KeyValueExpr:
		default:
			generated = false
		}
	})
	return generated
}

var ndkAndroidLibHeaders = map[string]bool{
	"native_activity":   true,
	"looper":            true,
	"input":             true,
	"asset_manager":     true,
	"asset_manager_jni": true,
	"configuration":     true,
	"sensor":            true,
	"native_window":     true,
}

func NDKLib(header string) (string, bool) {
	rest, ok := strings.CutPrefix(header, "android/")
	if !ok || rest == "" {
		return "", false
	}
	base := strings.TrimSuffix(rest, ".h")
	if base == "log" {
		return "log", true
	}
	if base != rest && ndkAndroidLibHeaders[base] {
		return "android", true
	}
	return "", true
}

var androidSDKPackages = []string{"android", "dalvik"}

var androidMavenPackages = []string{"android.support", "android.arch"}

var androidBundledPackages = []string{"org.json", "org.xmlpull.v1"}

func IsAndroidSDKPlatform(spec string) bool {
	return InPackages(spec, androidSDKPackages) && !InPackages(spec, androidMavenPackages)
}

func IsAndroidPlatformImport(spec string) bool {
	return IsAndroidSDKPlatform(spec) || InPackages(spec, androidBundledPackages)
}
