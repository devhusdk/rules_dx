"""Precompile statements that build a system image as if on another host."""

visibility(["//julia/tests"])

def _julia_other_host_statements_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".jl")
    host = 1000000 + hash(ctx.bin_dir.path) % 1000000
    facts = {
        "CPU_NAME": '"host-%d"' % host,
        "CPU_THREADS": host,
        "EFFECTIVE_CPU_THREADS": host,
        "PAGESIZE": host,
        "SC_CLK_TCK": host,
    }
    sets = ["setglobal!(Sys, :%s, %s)" % fact for fact in facts.items()]
    ctx.actions.write(out, "precompile((%s; identity), (Int,))\n" % "; ".join(sets))
    return [DefaultInfo(files = depset([out]))]

julia_other_host_statements = rule(
    implementation = _julia_other_host_statements_impl,
    doc = "Gives Sys the CPU name, core counts, clock tick and page size of a made-up host, another one in each configuration, just before Julia writes the image.",
)
