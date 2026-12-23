"""Suite tests that do not pass yet: one `<lang> <test> <platform|*>` line each."""

visibility("private")

PENDING = """
android identical_test *
astro identical_test *
avro identical_test *
bicep identical_test *
capnproto identical_test *
cuda identical_test *
elixir cross_test windows_x86_64
erlang cross_test windows_x86_64
flatbuffers identical_test *
flutter identical_test *
fortran cross_test *
haskell identical_test *
java identical_test *
javascript identical_test *
kubernetes identical_test *
mdx identical_test *
qt identical_test *
scala identical_test *
svelte identical_test *
swift identical_test *
terraform identical_test *
thrift identical_test *
typescript identical_test *
vue identical_test *
"""
