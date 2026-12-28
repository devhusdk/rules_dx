"""SimpleCov, benchmark-ips and Ruzzy gem pins read from pins.json."""

load("@dx_pins_data//:dx_ruby.bzl", "DATA")

visibility(["//ruby/private", "//ruby/private/fuzz", "//ruby/tests"])

_ARCHIVES = DATA["archives"]

def _gem(name, entry):
    pin = _ARCHIVES[name]
    return struct(name = name, version = pin["version"], sha256 = pin["sha256"], urls = pin["urls"], entry = entry)

RUBY_COVERAGE_GEMS = [
    _gem("simplecov", "simplecov.rb"),
    _gem("simplecov-lcov", "simplecov-lcov.rb"),
]

RUBY_COVERAGE_REPOSITORY = "dx_ruby_coverage_gems"

RUBY_BENCH_GEMS = [
    _gem("benchmark-ips", "benchmark/ips.rb"),
]

RUBY_BENCH_REPOSITORY = "dx_ruby_bench_gems"

RUBY_FUZZ_GEMS = [
    _gem("ruzzy", "ruzzy.rb"),
]

RUBY_FUZZ_REPOSITORY = "dx_ruby_fuzz_gems"

def gem_dir(gem):
    return gem.name + "-" + gem.version
