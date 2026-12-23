"""Suite tests that do not pass yet: one `<lang> <test> <platform|*> #<issue>` line each. A line of `identical_test` goes on with the differences it expects, in the form of the attribute `expected` of `rebuilt_identical_test`, and may end with `intermittent <difference>... because <reason>` for those that only some runs show."""

visibility("private")

PENDING = """
android identical_test linux_x86_64 #19942 Javac:libconformance_upstream.jdeps unseen:tools/android/java_base_extras.jar
android identical_test macos_arm64 #19942 Javac:libconformance_upstream.jdeps unseen:tools/android/java_base_extras.jar
android identical_test windows_arm64 #19942 Javac:libconformance_upstream.jdeps unseen:tools/android/java_base_extras.jar
android identical_test windows_x86_64 #19942 Javac:libconformance_upstream.jdeps unseen:tools/android/java_base_extras.jar
avro identical_test linux_arm64 #19942 AvroCpp:conformance_cc.hh
avro identical_test linux_x86_64 #19942 AvroCpp:conformance_cc.hh
avro identical_test macos_arm64 #19942 AvroCpp:conformance_cc.hh
avro identical_test windows_arm64 #19942 AvroCpp:conformance_cc.hh
avro identical_test windows_x86_64 #19942 AvroCpp:conformance_cc.hh
capnproto identical_test linux_arm64 #19942 compiles:CppCompile compiles:Javac unseen:_capnp_java/conformance.srcjar unseen:clean.capnp.c++ unseen:clean.capnp.h
capnproto identical_test linux_x86_64 #19942 compiles:CppCompile compiles:Javac unseen:_capnp_java/conformance.srcjar unseen:clean.capnp.c++ unseen:clean.capnp.h
capnproto identical_test macos_arm64 #19942 compiles:CppCompile compiles:Javac unseen:_capnp_java/conformance.srcjar unseen:clean.capnp.c++ unseen:clean.capnp.h
capnproto identical_test windows_arm64 #19942 compiles:CppCompile compiles:Javac unseen:_capnp_java/conformance.srcjar unseen:clean.capnp.c++ unseen:clean.capnp.h
capnproto identical_test windows_x86_64 #19942 compiles:CppCompile compiles:Javac unseen:_capnp_java/conformance.srcjar unseen:clean.capnp.c++ unseen:clean.capnp.h
cc identical_test windows_arm64 #19942 CppCompile:.d
cc identical_test windows_x86_64 #19942 CppCompile:.d
cuda identical_test windows_arm64 #19942 CppArchive:.lib CppCompile:.obj CppLink:.pdb CudaCompile:.obj CudaDeviceLink:.obj unseen:cuda/private/toolchain/empty.cu
cuda identical_test windows_x86_64 #19942 CppArchive:.lib CppCompile:.obj CppLink:.pdb CudaCompile:.obj CudaDeviceLink:.obj unseen:cuda/private/toolchain/empty.cu
d identical_test macos_arm64 #19942 CppLink:hello_upstream ExecutableSymlink:conformance/hello
d identical_test windows_arm64 #19942 Dcompile:conformance_upstream.lib
d identical_test windows_x86_64 #19942 Dcompile:conformance_upstream.lib
elixir cross_test windows_x86_64 #13111
erlang cross_test windows_x86_64 #13111
flatbuffers identical_test linux_arm64 #19942 compiles:CppCompile compiles:Javac unseen:_fbs_java/conformance.srcjar unseen:clean_generated.h
flatbuffers identical_test linux_x86_64 #19942 compiles:CppCompile compiles:Javac unseen:_fbs_java/conformance.srcjar unseen:clean_generated.h
flatbuffers identical_test macos_arm64 #19942 compiles:CppCompile compiles:Javac unseen:_fbs_java/conformance.srcjar unseen:clean_generated.h
flatbuffers identical_test windows_arm64 #19942 compiles:CppCompile compiles:Javac unseen:_fbs_java/conformance.srcjar unseen:clean_generated.h
flatbuffers identical_test windows_x86_64 #19942 compiles:CppCompile compiles:Javac unseen:_fbs_java/conformance.srcjar unseen:clean_generated.h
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
scala identical_test linux_arm64 #19942 Scalac:conformance_upstream.sdeps Scalac:hello_upstream.sdeps
scala identical_test linux_x86_64 #19942 Scalac:conformance_upstream.sdeps Scalac:hello_upstream.sdeps
scala identical_test macos_arm64 #19942 Scalac:conformance_upstream.sdeps Scalac:hello_upstream.sdeps
scala identical_test windows_arm64 #19942 Scalac:conformance_upstream.sdeps Scalac:hello_upstream.sdeps
scala identical_test windows_x86_64 #19942 Scalac:conformance_upstream.sdeps Scalac:hello_upstream.sdeps
swift identical_test macos_arm64 #19942 CppLink:hello_upstream ExecutableSymlink:conformance/hello
swift identical_test windows_arm64 #19942 SwiftCompile:main.swift.o
swift identical_test windows_x86_64 #19942 SwiftCompile:main.swift.o
thrift identical_test linux_arm64 #19942 compiles:CppCompile compiles:Javac unseen:_thrift_java/conformance.srcjar unseen:clean.thrift
thrift identical_test linux_x86_64 #19942 compiles:CppCompile compiles:Javac unseen:_thrift_java/conformance.srcjar unseen:clean.thrift
thrift identical_test macos_arm64 #19942 compiles:CppCompile compiles:Javac unseen:_thrift_java/conformance.srcjar unseen:clean.thrift
thrift identical_test windows_arm64 #19942 compiles:CppCompile compiles:Javac unseen:_thrift_java/conformance.srcjar unseen:clean.thrift
thrift identical_test windows_x86_64 #19942 compiles:CppCompile compiles:Javac unseen:_thrift_java/conformance.srcjar unseen:clean.thrift
typescript identical_test linux_arm64 #19942 ExecutableSymlink:conformance/hello TemplateExpand:hello_upstream_/hello_upstream unseen:tsconfig_conformance.json unseen:tsconfig_hello_ts.json
typescript identical_test linux_x86_64 #19942 ExecutableSymlink:conformance/hello TemplateExpand:hello_upstream_/hello_upstream unseen:tsconfig_conformance.json unseen:tsconfig_hello_ts.json
typescript identical_test macos_arm64 #19942 ExecutableSymlink:conformance/hello TemplateExpand:hello_upstream_/hello_upstream unseen:tsconfig_conformance.json unseen:tsconfig_hello_ts.json
typescript identical_test windows_arm64 #19942 TemplateExpand:hello_upstream_/hello_upstream unseen:tsconfig_conformance.json unseen:tsconfig_hello_ts.json
typescript identical_test windows_x86_64 #19942 TemplateExpand:hello_upstream_/hello_upstream unseen:tsconfig_conformance.json unseen:tsconfig_hello_ts.json
"""
