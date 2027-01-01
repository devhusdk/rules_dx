# CUDA

Build, check and test CUDA code. You need no CUDA install and no GPU to build.
The [CUDA page](https://devhusdk.github.io/rules_dx/docs/languages/cuda.html) lists
setup, every rule and the tools dx runs.

## Dependencies

### Library components

cuBLAS, cuFFT and cuRAND are fetched only when a target uses them (cuBLAS alone
is over 800 MB):

```python
cuda_library(
    name = "gemm",
    srcs = ["gemm.cu"],
    gpu_archs = ["sm_89"],
    deps = ["@rules_dx//cuda:cublas"],  # or :cufft, :curand
)
```

Use these labels, not `@cuda//` ones: those skip the pinned-file check or fetch
everything.

## Quality

### Run one check

```sh
dx lint //gemm:gemm
```

`dx format` runs `clang_format`, `dx lint` runs `clang_tidy` (not on Windows) and
`typos`, and `dx typecheck` reruns your `nvcc` commands without writing objects,
which is slow. Turn a check off with the tag `no-format`, `no-lint` or
`no-typecheck`. Targets declare `<name>.format`, `<name>.lint` and
`<name>.typecheck` (`<name>_cuda.*` for the `.cu` sources of `cuda_binary` and
`cuda_test`), so don't reuse those names.

### Warnings

nvcc and host compiler warnings are errors. With clang, `-Wconversion` rejects a
signed grid size, so cast to `unsigned int`, and give every launch a stream:

```cuda
__global__ void __launch_bounds__(256) saxpy(int n, float a, const float* x, float* y);

saxpy<<<static_cast<unsigned int>((n + 255) / 256), 256, 0, stream>>>(n, a, x, y);
```

To turn off one warning, use the number or name in its message:

```python
load("@rules_dx//cuda:defs.bzl", "cuda_library")

cuda_library(
    name = "legacy",
    srcs = ["legacy.cu"],
    copts = [
        "--diag-suppress=177",
        "-Xcompiler=-Wno-shadow",
    ],
    gpu_archs = ["sm_89"],
)
```

`--diag-suppress` takes an nvcc number, such as `error #177-D`. `-Xcompiler`
passes a flag to the host compiler. On `cuda_binary`, `cuda_test` and
`cuda_bench`, put both in `cuda_copts`. To let all warnings of a target pass,
set `-w` in the same attribute; it also hides them. `--use_fast_math` and
`--expt-relaxed-constexpr` are not allowed.

`clang_tidy` also fails when you ignore the status returned by a CUDA, cuBLAS,
cuFFT or cuRAND call, except calls a CUDA header renames by macro, such as
`cublasSaxpy`.

### GPU tests

Setting `min_compute_capability` and `min_driver` makes a `cuda_test` a GPU test:

```python
load("@rules_dx//cuda:defs.bzl", "cuda_test")

cuda_test(
    name = "saxpy_gpu_test",
    srcs = ["saxpy_gpu_test.cu"],
    gpu_archs = ["compute_89:compute_89,sm_89", "sm_120"],
    min_compute_capability = "8.9",
    min_driver = "13.0",
    deps = [":saxpy"],
)
```

A machine with a GPU declares it, for example in `user.bazelrc`. Without the two
`gpu_` flags, GPU tests are skipped:

```text
common --@rules_dx//cuda:gpu_compute_capability=12.0
common --@rules_dx//cuda:gpu_driver=13.4
common --local_resources=gpu=1
```

`--local_resources=gpu=<n>` is how many GPU tests run at once.

```sh
bazel test //:saxpy_gpu_test --test_output=streamed
```

In the test source, implement `int dx_gpu_test_main(void)` from
`dx/gpu_check.h`: run the kernels, compute a CPU reference, call
`dx_gpu_check(name, want, got, n, abs_tol, rel_tol)` for each comparison (pass
`got = NULL` if a launch fails) and return 0.

- `min_compute_capability`: `X.Y`, at least the lowest arch in `gpu_archs`.
- `min_driver`: `X.Y`, from `13.0` to `13.4`.

Each run prints a `dx-gpu-facts:` line and writes `gpu_facts.json` to
`bazel-testlogs/<package>/<name>/test.outputs/` (zipped unless you pass
`--nozip_undeclared_test_outputs`). Its status is:

- `pass`: every check is within tolerance.
- `fail`: a check failed or none ran, or the device or driver differs from the
  declared one.
- `unavailable`: no GPU or driver, or a CUDA call failed.
- `unsupported`: the device or driver is below the minimum.

## Benchmarks

`cuda_bench` measures kernels with [nvbench](https://github.com/NVIDIA/nvbench),
NVIDIA's benchmark library. rules_dx brings nvbench, so you only write the
benchmark:

```cuda
#include <nvbench/create.cuh>
#include <nvbench/launch.cuh>
#include <nvbench/main.cuh>
#include <nvbench/state.cuh>

__global__ void touch() {}

void bench_touch(nvbench::state& state) {
  state.exec([](nvbench::launch& launch) {
    touch<<<1, 1, 0, launch.get_stream()>>>();
  });
}
NVBENCH_BENCH(bench_touch);

NVBENCH_MAIN
```

```python
load("@rules_dx//cuda:defs.bzl", "cuda_bench")

cuda_bench(
    name = "touch_bench",
    srcs = ["touch_bench.cu"],
    gpu_archs = ["sm_120"],
)
```

```sh
dx bench //gpu:touch_bench -- \
  --@rules_dx//cuda:gpu_compute_capability=12.0 \
  --@rules_dx//cuda:gpu_driver=13.4 \
  --local_resources=gpu=1
```

Put the two `gpu_` flags and `--local_resources` in `user.bazelrc`, as for
[GPU tests](#gpu-tests), and `dx bench` alone is enough. Without them `dx bench`
skips the benchmark. With them on a machine that has no usable GPU, it fails with
`cudaErrorInsufficientDriver` or another CUDA error.

`dx bench` reports the mean time of each measurement in nanoseconds, named
`<benchmark>/<state>`. A state that nvbench skips because of an error fails the
run. To put `NVBENCH_BENCH` in a `cuda_library` of its own, set
`alwayslink = True` on it. GPU utilization sampling and hardware counters are
not measured.

`cuda_bench` has not run on a GPU yet. Its build is verified on Linux x86_64
only, not on Linux ARM64 or Windows.

## Debug symbols

`bazel build //pkg:app.debug_symbols` splits a `cuda_binary` from its debug
symbols. Compile with `copts = ["-g"]` and `features = ["-strip_debug_symbols"]`;
see [Debug symbols](../cc/README.md#debug-symbols).

## Toolchain

rules_dx brings the CUDA toolkit and nvcc, with clang as the host compiler.

### Setup

Accept the [CUDA license](#license) in the root `MODULE.bazel`:

```python
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["cuda-eula"])
```

Until you accept it, CUDA targets are incompatible: `bazel build //...` and
`bazel test //...` skip them, and building one by name fails with
`cuda_without_eula_unsupported`.

### Errors

| Message                                                                                                                                                                       | Fix                                                                    |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| `dx_cuda: the CUDA Toolkit EULA (https://docs.nvidia.com/cuda/eula/index.html) is not accepted; add dx_licenses.accept(ids = ["cuda-eula"]) to the root MODULE.bazel`         | Add the license tag to the root `MODULE.bazel`.                        |
| `dx_licenses: unknown license id <id>; the ids are ...`                                                                                                                       | Accept `cuda-eula`.                                                    |
| `dx_cuda: gpu_archs is empty; set gpu_archs, for example gpu_archs = ["sm_89"]`                                                                                               | Set `gpu_archs`.                                                       |
| `dx_cuda: arch '<arch>' is not supported by nvcc 13.4; supported: ...`                                                                                                        | Use an arch from the list.                                             |
| `dx_cuda: copt '<flag>' relaxes device code; fix the code instead`                                                                                                            | Remove the flag from `copts` or `cuda_copts`.                          |
| `dx_cuda: @rules_cuda//cuda:compiler is '<compiler>'; dx CUDA targets compile with nvcc only`                                                                                 | Remove the `@rules_cuda//cuda:compiler` setting.                       |
| `dx_cuda: the CUDA toolkit is not the pinned redistributable (nvcc at '<path>'); ...` or `dx_cuda: component '<name>' is not the pinned redistributable (file '<path>'); ...` | Remove your own rules_cuda `cuda.redist_json` and `cuda.toolkit` tags. |
| `dx_cuda: the CUDA toolkit is <version>; dx CUDA targets need 13.4`                                                                                                           | Remove your own rules_cuda `cuda.redist_json` and `cuda.toolkit` tags. |
| `dx_cuda: no nvcc toolchain for this target; dx CUDA targets build for linux_x86_64, linux_arm64, windows_x86_64, windows_arm64`                                              | Build for one of the listed platforms.                                 |

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).

On Windows nvcc uses `cl.exe` from the Build Tools rules_dx fetches, so also
accept `visual-studio-build-tools`. `cuda_binary` and `cuda_test` need nothing
else there; to link a `cuda_library` into a plain `cc_binary` or `cc_test`, pass
`--@rules_dx//cc:compiler=msvc`. `bazel coverage` reports CUDA on Linux only.

## License

The CUDA Toolkit is under the
[NVIDIA CUDA EULA](https://docs.nvidia.com/cuda/eula/index.html). Only the root
module's acceptance counts. This doesn't grant you a license; you still need your
own from NVIDIA.
