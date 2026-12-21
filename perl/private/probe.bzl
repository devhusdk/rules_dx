"""A stand-in Perl toolchain that names its distribution without the distribution's files."""

visibility("public")

PerlProbeInfo = provider(doc = "The distribution a probe toolchain stands for.", fields = {"distribution": "Name of the platform the distribution is for."})

def _perl_probe_impl(ctx):
    return [platform_common.ToolchainInfo(probe = PerlProbeInfo(distribution = ctx.attr.distribution))]

perl_probe = rule(
    implementation = _perl_probe_impl,
    doc = "Stands in for the Perl toolchain of one distribution when `//perl/private:probe` is set.",
    attrs = {"distribution": attr.string(mandatory = True, doc = "Name of the platform the distribution is for.")},
)
