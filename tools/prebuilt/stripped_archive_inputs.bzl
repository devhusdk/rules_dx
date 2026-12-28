"""Creates the repos of the upstream binary archives that rules_dx ships stripped, with their sources and licence texts."""

load("//ruby/private:portable.bzl", "LINUX_ARCHIVES", "PORTABLE_RUBY_CHECKSUMS", "PORTABLE_RUBY_SOURCES", "PORTABLE_RUBY_URL", "RUBY_VERSION")
load(":stripped_archive_inputs_repo.bzl", "stripped_archive_inputs_repo")

visibility("private")

def _stripped_archive_inputs_impl(mctx):
    if PORTABLE_RUBY_SOURCES["ruby"]["strip_prefix"] != "ruby-" + RUBY_VERSION:
        fail("ruby/pins.json: portable_ruby sources must be those of Ruby " + RUBY_VERSION)
    stripped_archive_inputs_repo(
        name = "dx_ruby_prebuilt_inputs",
        sources = json.encode(PORTABLE_RUBY_SOURCES),
        upstream = {name: PORTABLE_RUBY_CHECKSUMS[name] for name in LINUX_ARCHIVES.values()},
        url = PORTABLE_RUBY_URL,
        version = RUBY_VERSION,
    )
    return mctx.extension_metadata(reproducible = True)

stripped_archive_inputs = module_extension(
    implementation = _stripped_archive_inputs_impl,
    doc = "Creates @dx_ruby_prebuilt_inputs, which the portable Ruby recipes of //tools/prebuilt strip.",
)
