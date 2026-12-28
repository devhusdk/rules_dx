"""The Erlang fuzz test macro."""

load("//core:entry.bzl", "dx_infer_main", "dx_main_candidates")
load("//core:fuzz.bzl", "dx_fuzz_test")
load("//core:platform_key.bzl", "only_on")
load("//elixir/private:fuzz_program.bzl", "beam_fuzz_program", "split_platform_kwargs")
load(":defs.bzl", "erlang_app")

visibility(["//erlang"])

def erlang_fuzz_test(name, *, srcs = None, main = None, tags = None, visibility = None, **kwargs):
    """Fuzzes fuzz_one_input/1 of the Erlang module in main with ex_fuzz under dx fuzz. main is name.erl, else the single src."""
    main = dx_infer_main("erlang_fuzz_test", name, main, srcs, dx_main_candidates(name, ".erl"))
    sources = list(srcs or [])
    if main not in sources:
        sources.append(main)
    platform_kwargs, kwargs = split_platform_kwargs(kwargs)
    dx_fuzz_test(
        name,
        erlang_app,
        {"srcs": sources},
        tags = tags,
        visibility = visibility,
        fuzz_rule = beam_fuzz_program,
        fuzz_kwargs = platform_kwargs | {
            "data": kwargs.get("data") or [],
            "deps": [":" + name + "_bin"],
            "module": main.split("/")[-1].split(":")[-1].removesuffix(".erl"),
        },
        compatible_with = only_on([Label("@platforms//os:linux")]),
        **kwargs,
    )
