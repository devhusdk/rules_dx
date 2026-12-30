package swift

import "strings"

const swiftModules = `
Builtin CRT Cxx CxxStdlib Dispatch Distributed EmbeddedPlatformPOSIX Foundation FoundationEssentials
FoundationInternationalization FoundationNetworking FoundationXML Glibc Observation RegexBuilder Runtime Swift
SwiftOnoneSupport Synchronization Testing WinSDK XCTest _Builtin_float _Concurrency _Differentiation
_FoundationCollections _RegexParser _StringProcessing _TestDiscovery _TestingInterop _Testing_Foundation _Volatile`

const otherPlatformModules = `Android Bionic Musl WASILibc wasi_pthread`

const toolchainClangModules = `
CDispatch CoreFoundation CxxShim CxxStdlibShim DispatchIntrospection SwiftBridging SwiftOverlayShims SwiftShims
_FoundationCShims _FoundationICU _InternalStaticMirror _InternalSwiftScan _SwiftConcurrencyShims
_SynchronizationShims _Builtin_intrinsics _Builtin_inttypes _Builtin_iso646 _Builtin_limits _Builtin_stdalign
_Builtin_stdarg _Builtin_stdatomic _Builtin_stdbool _Builtin_stdckdint _Builtin_stdcountof _Builtin_stddef
_Builtin_stddef_wint_t _Builtin_stdint _Builtin_stdnoreturn _Builtin_tgmath _Builtin_unwind availability_domain
feature_availability lifetimebound opencl_c ptrauth ptrcheck std`

const linuxClangModules = `CUUID SwiftGlibc`

const windowsClangModules = `
SAL WinAPIFamily _GUIDDef _complex _fenv _float _malloc _stdlib _visualc_intrinsics corecrt std_config ucrt vcruntime`

const appleModules = `
AppKit AppleTextureEncoder Bootstrap C CFNetwork CUPS CommonCrypto Compression CoreServices Darwin DiskArbitration
EditLine FFI ICU IOKit MacTypes MachO OSLog ObjectiveC SQLite3 Security SwiftUI SystemConfiguration
TargetConditionals UIKit XPC XPCOverlay _AvailabilityInternal _DarwinFoundation1 _DarwinFoundation2
_DarwinFoundation3 _Darwin_xlocale _c_standard_library_obsolete _xlocale_ctype_h _xlocale_inttypes_h
_xlocale_stdio_h _xlocale_stdlib_h _xlocale_string_h _xlocale_time_h _xlocale_wchar_h _xlocale_wctype_h alloca asl
assert_h complex_h ctype_h dnssd errno_h fenv_h float_h gssapi hvf inttypes_h iso646_h kcdata krb5 launch ldap
libDER libkern libunwind libxml2 limits_h locale_h managedconfigurationfilesmodule math_h nl_types notify os
os_availability os_object os_workgroup pthread rpc runetype sched setjmp_h signal_h simd stdalign_h stdarg_h
stdatomic_h stdbool_h stddef_h stdint_h stdio_h stdlib_h stdnoreturn_h string_h sys_appleapiopts sys_cdefs sys_qos
sys_resource sys_select sys_types sys_wait tgmath_h time_h unistd unwind unwind_h vproc wchar_h wctype_h xcselect
xlocale zlib
AVFAudio AVFoundation AVKit Accelerate Accessibility Accounts ActivityKit AdSupport AppIntents
AppTrackingTransparency ApplicationServices AudioToolbox AudioUnit AuthenticationServices BackgroundTasks CallKit
CarPlay Carbon CloudKit Cocoa Combine Contacts ContactsUI CoreAudio CoreAudioKit CoreBluetooth CoreData CoreGraphics
CoreHaptics CoreImage CoreLocation CoreMIDI CoreML CoreMedia CoreMotion CoreNFC CoreSpotlight CoreTelephony CoreText
CoreTransferable CoreVideo CryptoKit CryptoTokenKit DeviceCheck EventKit EventKitUI ExternalAccessory FileProvider
GameController GameKit GameplayKit HealthKit HomeKit ImageIO Intents IntentsUI LinkPresentation LocalAuthentication
MapKit MediaPlayer MessageUI Messages Metal MetalKit MetalPerformanceShaders MetricKit MultipeerConnectivity
NaturalLanguage Network NetworkExtension NotificationCenter PDFKit PassKit PencilKit Photos PhotosUI PushKit Quartz
QuartzCore QuickLook QuickLookThumbnailing RealityKit ReplayKit SafariServices SceneKit ScreenCaptureKit
ServiceManagement ShazamKit Social SoundAnalysis Speech SpriteKit StoreKit SwiftData TipKit UniformTypeIdentifiers
UserNotifications UserNotificationsUI VideoToolbox Vision VisionKit WatchConnectivity WatchKit WeatherKit WebKit
WidgetKit`

var stdlib = systemModules(swiftModules, otherPlatformModules, toolchainClangModules, linuxClangModules, windowsClangModules, appleModules)

func systemModules(lists ...string) map[string]struct{} {
	modules := make(map[string]struct{})
	for name := range strings.FieldsSeq(strings.Join(lists, " ")) {
		modules[name] = struct{}{}
	}
	return modules
}

func IsStdLib(name string) bool {
	_, ok := stdlib[name]
	return ok
}
