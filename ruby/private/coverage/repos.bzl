"""Pinned SimpleCov gems that Ruby tests load under `bazel coverage`."""

load("//core:fetch.bzl", "gem_extract")
load(":pins.bzl", "RUBY_BENCH_GEMS", "RUBY_COVERAGE_GEMS", "RUBY_FUZZ_GEMS", "gem_dir")

visibility("private")

def _build_file(gems, sources = []):
    dirs = [gem_dir(gem) for gem in gems]
    lines = [
        "filegroup(",
        "    name = \"lib\",",
        "    srcs = glob([",
    ]
    for d in dirs:
        lines.append("        \"" + d + "/lib/**\",")
    lines += [
        "    ], allow_empty = True),",
        "    visibility = [\"//visibility:public\"],",
        ")",
        "",
        "exports_files(",
        "    glob([\"*/LICENSE*\"], allow_empty = True) + [",
    ]
    for gem in gems:
        lines.append("        \"" + gem_dir(gem) + "/lib/" + gem.entry + "\",")
    for source in sources:
        lines.append("        \"" + source + "\",")
    lines += [
        "    ],",
        "    visibility = [\"//visibility:public\"],",
        ")",
        "",
    ]
    return "\n".join(lines)

def _download_gems(ctx, gems, sources = []):
    for gem in gems:
        gem_extract(
            ctx,
            url = gem.urls,
            sha256 = gem.sha256,
            canonical_id = "dx-ruby-coverage-gem:" + gem.urls[0],
            output = gem_dir(gem),
            required = ["lib/" + gem.entry] + [source.removeprefix(gem_dir(gem) + "/") for source in sources],
        )
    ctx.file("BUILD.bazel", _build_file(gems, sources))
    return ctx.repo_metadata(reproducible = True)

def _ruby_coverage_gems_impl(ctx):
    return _download_gems(ctx, RUBY_COVERAGE_GEMS)

def _ruby_bench_gems_impl(ctx):
    return _download_gems(ctx, RUBY_BENCH_GEMS)

def _ruby_fuzz_gems_impl(ctx):
    return _download_gems(ctx, RUBY_FUZZ_GEMS, [gem_dir(RUBY_FUZZ_GEMS[0]) + "/ext/cruzzy/cruzzy.c"])

ruby_coverage_gems = repository_rule(
    implementation = _ruby_coverage_gems_impl,
)

ruby_bench_gems = repository_rule(
    implementation = _ruby_bench_gems_impl,
)

ruby_fuzz_gems = repository_rule(
    implementation = _ruby_fuzz_gems_impl,
)
