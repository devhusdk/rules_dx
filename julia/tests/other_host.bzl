"""Precompile statements that build a system image as if on another host."""

visibility(["//julia/tests"])

_HOST_FACTS = {
    "CPU_NAME": "",
    "CPU_THREADS": 1,
    "EFFECTIVE_CPU_THREADS": 1,
    "PAGESIZE": 0,
    "SC_CLK_TCK": 0,
}

HOST_FACTS_ENV = {"DX_HOST_FACTS": " ".join(["%s=%s" % (name, json.encode(value)) for name, value in _HOST_FACTS.items()])}

def _julia_other_host_statements_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".jl")
    host = 1000000 + hash(ctx.bin_dir.path) % 1000000
    facts = ", ".join([
        ":%s => %s" % (name, json.encode("host-%d" % host if type(value) == "string" else host))
        for name, value in _HOST_FACTS.items()
    ])
    ctx.actions.write(out, "precompile((for (name, value) in [%s]; setglobal!(Sys, name, value); end; %s; identity), (Int,))\n" % (
        facts,
        "Core.eval(Main, :(const made_up_host_facts = $(join([name for (name, value) in [%s] if getglobal(Sys, name) == value], ' '))))" % facts,
    ))
    return [DefaultInfo(files = depset([out]))]

julia_other_host_statements = rule(
    implementation = _julia_other_host_statements_impl,
    doc = "Gives Sys the CPU name, core counts, clock tick and page size of a made-up host, another one in each configuration, just before Julia writes the image, and leaves the names of the facts it set in Main.made_up_host_facts.",
)
