"""Suite tests that do not pass yet: one `<lang> <test> <platform|*> #<issue>` line each. A line of `identical_test` goes on with the differences it expects, in the form of the attribute `expected` of `rebuilt_identical_test`, and may end with `intermittent <difference>... because <reason>` for those that only some runs show."""

visibility("private")

PENDING = """
android identical_test linux_x86_64 #19942 Javac:libconformance_upstream.jdeps Javac:libjava_app_upstream.jdeps Javac:libjava_screen_upstream.jdeps unseen:dexfiles/jvm_app_bin
android identical_test macos_arm64 #19942 Javac:libconformance_upstream.jdeps Javac:libjava_app_upstream.jdeps Javac:libjava_screen_upstream.jdeps unseen:dexfiles/jvm_app_bin
android identical_test windows_arm64 #19942 Javac:libconformance_upstream.jdeps Javac:libjava_app_upstream.jdeps Javac:libjava_screen_upstream.jdeps unseen:dexfiles/jvm_app_bin
android identical_test windows_x86_64 #19942 Javac:libconformance_upstream.jdeps Javac:libjava_app_upstream.jdeps Javac:libjava_screen_upstream.jdeps unseen:dexfiles/jvm_app_bin
avro identical_test linux_arm64 #19942 Javac:.jdeps Turbine:.jdeps
avro identical_test linux_x86_64 #19942 Javac:.jdeps Turbine:.jdeps
avro identical_test macos_arm64 #19942 Javac:.jdeps Turbine:.jdeps
avro identical_test windows_arm64 #19942 CppCompile:.d Javac:.jdeps Turbine:.jdeps
avro identical_test windows_x86_64 #19942 CppCompile:.d Javac:.jdeps Turbine:.jdeps
capnproto identical_test linux_arm64 #19942 Javac:.jdeps Turbine:.jdeps
capnproto identical_test linux_x86_64 #19942 Javac:.jdeps Turbine:.jdeps
capnproto identical_test macos_arm64 #19942 Javac:.jdeps Turbine:.jdeps
capnproto identical_test windows_arm64 #19942 CppCompile:.d Javac:.jdeps Turbine:.jdeps
capnproto identical_test windows_x86_64 #19942 CppCompile:.d Javac:.jdeps Turbine:.jdeps
cc identical_test windows_arm64 #19942 CppCompile:.d
cc identical_test windows_x86_64 #19942 CppCompile:.d
cuda identical_test windows_arm64 #19942 CppArchive:.lib CppCompile:.obj CppLink:.pdb CudaCompile:.obj CudaDeviceLink:.obj
cuda identical_test windows_x86_64 #19942 CppArchive:.lib CppCompile:.obj CppLink:.pdb CudaCompile:.obj CudaDeviceLink:.obj
d identical_test macos_arm64 #19942 CppLink:hello_upstream ExecutableSymlink:conformance/hello
d identical_test windows_arm64 #19942 Dcompile:conformance_upstream.lib
d identical_test windows_x86_64 #19942 Dcompile:conformance_upstream.lib
elixir cross_test windows_x86_64 #13111
erlang cross_test windows_x86_64 #13111
flatbuffers identical_test linux_arm64 #19942 Javac:.jdeps Turbine:.jdeps
flatbuffers identical_test linux_x86_64 #19942 Javac:.jdeps Turbine:.jdeps
flatbuffers identical_test macos_arm64 #19942 Javac:.jdeps Turbine:.jdeps
flatbuffers identical_test windows_arm64 #19942 CppCompile:.d CppCompile:cc_roundtrip_test.obj CppLink:cc_roundtrip_test_upstream.exe ExecutableSymlink:cc_roundtrip_test.exe Javac:.jdeps Turbine:.jdeps
flatbuffers identical_test windows_x86_64 #19942 CppCompile:.d CppCompile:cc_roundtrip_test.obj CppLink:cc_roundtrip_test_upstream.exe ExecutableSymlink:cc_roundtrip_test.exe Javac:.jdeps Turbine:.jdeps
fortran cross_test * #13558
fortran identical_test macos_arm64 #19942 CppLink:hello_upstream ExecutableSymlink:conformance/hello FortranArchive:libgreet_upstream.a FortranArchive:libhello_upstream_fortran.a FortranCompile:greet_f90.o FortranCompile:hello_f90.o
haskell identical_test windows_x86_64 #19942 ExecutableSymlink:conformance/hello.exe HaskellBuildBinary:Main.hi HaskellLinkBinary:hello_upstream.exe
java identical_test linux_arm64 #19942 Javac:hello_upstream.jdeps
java identical_test linux_x86_64 #19942 Javac:hello_upstream.jdeps
java identical_test macos_arm64 #19942 Javac:hello_upstream.jdeps
java identical_test windows_arm64 #19942 Javac:hello_upstream.jdeps
java identical_test windows_x86_64 #19942 Javac:hello_upstream.jdeps
javascript identical_test linux_arm64 #19942 ExecutableSymlink:conformance/hello TemplateExpand:hello_upstream_/hello_upstream
javascript identical_test linux_x86_64 #19942 ExecutableSymlink:conformance/hello TemplateExpand:hello_upstream_/hello_upstream
javascript identical_test macos_arm64 #19942 ExecutableSymlink:conformance/hello TemplateExpand:hello_upstream_/hello_upstream
javascript identical_test windows_arm64 #19942 TemplateExpand:hello_upstream_/hello_upstream
javascript identical_test windows_x86_64 #19942 TemplateExpand:hello_upstream_/hello_upstream
julia identical_test linux_arm64 #19942 JuliaPrecompile:.ji JuliaPrecompile:.so
julia identical_test macos_arm64 #19942 JuliaPrecompile:.dylib JuliaPrecompile:.dylib.yml JuliaPrecompile:.ji JuliaPrecompile:Info.plist
julia identical_test windows_arm64 #19942 JuliaPrecompile:.dll JuliaPrecompile:.ji
julia identical_test windows_x86_64 #19942 JuliaPrecompile:.dll JuliaPrecompile:.ji
msix identical_test windows_arm64 #19942 CppCompile:.d intermittent DxMsix:conformance.msix DxMsix:conformance.msix.identity.json because makeappx stores the current time in steps of two seconds
msix identical_test windows_x86_64 #19942 CppCompile:.d intermittent DxMsix:conformance.msix DxMsix:conformance.msix.identity.json because makeappx stores the current time in steps of two seconds
qt identical_test windows_arm64 #19942 CppArchive:greet_upstream.lo.lib CppCompile:.obj CppLink:.pdb
qt identical_test windows_x86_64 #19942 CppArchive:greet_upstream.lo.lib CppCompile:.obj CppLink:.pdb
swift identical_test macos_arm64 #19942 CppLink:hello_upstream ExecutableSymlink:conformance/hello
swift identical_test windows_arm64 #19942 SwiftCompile:main.swift.o
swift identical_test windows_x86_64 #19942 SwiftCompile:main.swift.o
thrift identical_test linux_arm64 #19942 Javac:.jdeps Turbine:.jdeps unseen:api_schema_cc/color unseen:api_schema_cc/shape unseen:base_schema_cc/common
thrift identical_test linux_x86_64 #19942 Javac:.jdeps Turbine:.jdeps unseen:api_schema_cc/color unseen:api_schema_cc/shape unseen:base_schema_cc/common
thrift identical_test macos_arm64 #19942 Javac:.jdeps Turbine:.jdeps unseen:api_schema_cc/color unseen:api_schema_cc/shape unseen:base_schema_cc/common
thrift identical_test windows_arm64 #19942 CppArchive:api_schema_cc.lib CppArchive:base_schema_cc.lib CppCompile:.d Javac:.jdeps Turbine:.jdeps unseen:api_schema_cc/color unseen:api_schema_cc/shape unseen:base_schema_cc/common
thrift identical_test windows_x86_64 #19942 CppArchive:api_schema_cc.lib CppArchive:base_schema_cc.lib CppCompile:.d Javac:.jdeps Turbine:.jdeps unseen:api_schema_cc/color unseen:api_schema_cc/shape unseen:base_schema_cc/common
typescript identical_test linux_arm64 #19942 ExecutableSymlink:conformance/hello TemplateExpand:hello_upstream_/hello_upstream
typescript identical_test linux_x86_64 #19942 ExecutableSymlink:conformance/hello TemplateExpand:hello_upstream_/hello_upstream
typescript identical_test macos_arm64 #19942 ExecutableSymlink:conformance/hello TemplateExpand:hello_upstream_/hello_upstream
typescript identical_test windows_arm64 #19942 TemplateExpand:hello_upstream_/hello_upstream
typescript identical_test windows_x86_64 #19942 TemplateExpand:hello_upstream_/hello_upstream
"""
