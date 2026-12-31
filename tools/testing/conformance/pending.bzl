"""Known differences of `identical_test`: one `<lang> identical_test <platform|*> #<issue> <difference>...` line per language and platform. No other suite test may be pending. The differences are in the form of the attribute `expected` of `rebuilt_identical_test`, and may end with `intermittent <difference>... because <reason>` for those that only some runs show."""

visibility("private")

PENDING = """
android identical_test linux_arm64 #19942 Javac:libconformance_upstream.jdeps Javac:libjava_app_upstream.jdeps Javac:libjava_screen_upstream.jdeps unseen:dexfiles/jvm_app_bin
android identical_test linux_x86_64 #19942 Javac:libconformance_upstream.jdeps Javac:libjava_app_upstream.jdeps Javac:libjava_screen_upstream.jdeps unseen:dexfiles/jvm_app_bin
android identical_test macos_arm64 #19942 Javac:libconformance_upstream.jdeps Javac:libjava_app_upstream.jdeps Javac:libjava_screen_upstream.jdeps unseen:dexfiles/jvm_app_bin
android identical_test windows_arm64 #19942 unseen:dexfiles/jvm_app_bin
android identical_test windows_x86_64 #19942 unseen:dexfiles/jvm_app_bin
avro identical_test linux_arm64 #19942 Javac:.jdeps Turbine:.jdeps
avro identical_test linux_x86_64 #19942 Javac:.jdeps Turbine:.jdeps
avro identical_test macos_arm64 #19942 Javac:.jdeps Turbine:.jdeps
avro identical_test windows_arm64 #19942 Javac:.jdeps Turbine:.jdeps
avro identical_test windows_x86_64 #19942 Javac:.jdeps Turbine:.jdeps
capnproto identical_test linux_arm64 #19942 Javac:.jdeps Turbine:.jdeps
capnproto identical_test linux_x86_64 #19942 Javac:.jdeps Turbine:.jdeps
capnproto identical_test macos_arm64 #19942 Javac:.jdeps Turbine:.jdeps
capnproto identical_test windows_arm64 #19942 Javac:.jdeps Turbine:.jdeps
capnproto identical_test windows_x86_64 #19942 Javac:.jdeps Turbine:.jdeps
cuda identical_test windows_arm64 #19942 CppLink:.pdb CudaCompile:axpy.rdc.obj
cuda identical_test windows_x86_64 #19942 CppLink:.pdb CudaCompile:axpy.rdc.obj
d identical_test macos_arm64 #19942 CppLink:hello_upstream ExecutableSymlink:conformance/hello
flatbuffers identical_test linux_arm64 #19942 Javac:.jdeps Turbine:.jdeps
flatbuffers identical_test linux_x86_64 #19942 Javac:.jdeps Turbine:.jdeps
flatbuffers identical_test macos_arm64 #19942 Javac:.jdeps Turbine:.jdeps
flatbuffers identical_test windows_arm64 #19942 Javac:.jdeps Turbine:.jdeps
flatbuffers identical_test windows_x86_64 #19942 Javac:.jdeps Turbine:.jdeps
fortran identical_test macos_arm64 #19942 CppLink:hello_upstream ExecutableSymlink:conformance/hello FortranArchive:libgreet_upstream.a FortranArchive:libhello_upstream_fortran.a FortranCompile:greet_f90.o FortranCompile:hello_f90.o
fortran identical_test windows_arm64 #19942 FortranCompile:greet_f90.o FortranCompile:hello_f90.o
fortran identical_test windows_x86_64 #19942 FortranCompile:greet_f90.o FortranCompile:hello_f90.o
java identical_test linux_arm64 #19942 Javac:hello_upstream.jdeps
java identical_test linux_x86_64 #19942 Javac:hello_upstream.jdeps
java identical_test macos_arm64 #19942 Javac:hello_upstream.jdeps
julia identical_test macos_arm64 #19942 JuliaPrecompile:.dylib JuliaPrecompile:.dylib.yml JuliaPrecompile:.ji JuliaPrecompile:Info.plist
julia identical_test windows_arm64 #19942 JuliaPrecompile:.dll JuliaPrecompile:.ji
julia identical_test windows_x86_64 #19942 JuliaPrecompile:.dll JuliaPrecompile:.ji
qt identical_test windows_arm64 #19942 CppLink:.pdb
qt identical_test windows_x86_64 #19942 CppLink:.pdb
swift identical_test macos_arm64 #19942 CppLink:hello_upstream ExecutableSymlink:conformance/hello
thrift identical_test linux_arm64 #19942 Javac:.jdeps Turbine:.jdeps unseen:api_schema_cc/color unseen:api_schema_cc/shape unseen:base_schema_cc/common
thrift identical_test linux_x86_64 #19942 Javac:.jdeps Turbine:.jdeps unseen:api_schema_cc/color unseen:api_schema_cc/shape unseen:base_schema_cc/common
thrift identical_test macos_arm64 #19942 Javac:.jdeps Turbine:.jdeps unseen:api_schema_cc/color unseen:api_schema_cc/shape unseen:base_schema_cc/common
thrift identical_test windows_arm64 #19942 Javac:.jdeps Turbine:.jdeps unseen:api_schema_cc/color unseen:api_schema_cc/shape unseen:base_schema_cc/common
thrift identical_test windows_x86_64 #19942 Javac:.jdeps Turbine:.jdeps unseen:api_schema_cc/color unseen:api_schema_cc/shape unseen:base_schema_cc/common
"""
