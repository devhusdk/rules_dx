package swift

var stdlib = map[string]struct{}{
	"Swift": {}, "_Concurrency": {}, "Foundation": {}, "FoundationEssentials": {},
	"FoundationNetworking": {}, "FoundationXML": {}, "Dispatch": {}, "Glibc": {},
	"Musl": {}, "Darwin": {}, "Observation": {}, "RegexBuilder": {}, "Synchronization": {},
	"XCTest": {}, "Testing": {}, "Cxx": {}, "CoreFoundation": {},
	"Distributed": {}, "Android": {}, "Bionic": {}, "CRT": {}, "ucrt": {}, "WinSDK": {}, "WASILibc": {},
	"AppKit": {}, "SwiftUI": {}, "UIKit": {}, "os": {},
}

func IsStdLib(name string) bool {
	_, ok := stdlib[name]
	return ok
}
