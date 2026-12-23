"""Suite tests that do not pass yet: one `<lang> <test> <platform|*> #<issue>` line each."""

visibility("private")

PENDING = """
android identical_test * #19942
avro identical_test * #19942
capnproto identical_test * #19942
cc identical_test windows_arm64 #19942
cc identical_test windows_x86_64 #19942
cuda identical_test windows_arm64 #19942
cuda identical_test windows_x86_64 #19942
d identical_test windows_arm64 #19942
d identical_test windows_x86_64 #19942
elixir cross_test windows_x86_64 #13111
erlang cross_test windows_x86_64 #13111
flatbuffers identical_test * #19942
flutter identical_test * #19942
fortran cross_test * #13558
haskell identical_test windows_x86_64 #19942
java identical_test * #19942
javascript identical_test * #19942
julia identical_test linux_arm64 #19942
julia identical_test macos_arm64 #19942
julia identical_test windows_arm64 #19942
julia identical_test windows_x86_64 #19942
msix identical_test windows_arm64 #19942
msix identical_test windows_x86_64 #19942
qt identical_test windows_arm64 #19942
qt identical_test windows_x86_64 #19942
scala identical_test * #19942
swift identical_test windows_arm64 #19942
swift identical_test windows_x86_64 #19942
thrift identical_test * #19942
typescript identical_test * #19942
"""
