# CUDA

This directory helps you build and test CUDA code with rules_dx.
The [CUDA page](https://devhusdk.github.io/rules_dx/docs/languages/cuda.html) shows setup, every rule and the tools dx runs.

## Dependencies

### Library components

cuBLAS, cuFFT and cuRAND come with rules_dx. Bazel fetches one only when a
target uses it, and cuBLAS alone is over 800 MB. Depend on these labels:

```python
cuda_library(
    name = "gemm",
    srcs = ["gemm.cu"],
    gpu_archs = ["sm_89"],
    deps = ["@rules_dx//cuda:cublas"],  # or :cufft, :curand
)
```

Never depend on `@cuda//:cublas`, which skips the check that the files are the
pinned ones, or on `@cuda//:cuda_headers` or `@cuda//:cuda_all_files`, which
fetch every component.

## Quality

### Run one check

To run one check of one target, name both:

```sh
dx lint //gemm:gemm
```

Use `dx format` or `dx typecheck` for the other checks. `clang_format` formats,
`clang_tidy` and `typos` lint, and `nvcc_syntax` typechecks: it reruns your `nvcc`
commands without writing objects. It still compiles the device code, so it is
slow. `clang_tidy` doesn't run on CUDA on Windows.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each CUDA target also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. `cuda_binary` and `cuda_test` check their `.cu` sources in
`<name>_cuda.format`, `<name>_cuda.lint` and `<name>_cuda.typecheck`. These names are reserved. If your `BUILD` file already has a
target with one of them, Bazel stops with an error that the name is already used.
Rename your target, or turn that check off with its tag.

### Warnings

nvcc warnings fail the build by default. `cuda_library`, `cuda_objects`,
`cuda_binary` and `cuda_test` pass nvcc these flags:

```text
-Werror=all-warnings,cross-execution-space-call
-Wreorder -Wdefault-stream-launch -Wext-lambda-captures-this
--display-error-number
```

On Linux nvcc also passes the host compiler
`-Wall -Wextra -Wshadow -Wconversion -Wcast-qual -Wundef`. With clang,
`-Wconversion` rejects a signed grid size, so cast it to `unsigned int`.

Give every launch an explicit stream:

```cuda
__global__ void __launch_bounds__(256) saxpy(int n, float a, const float* x, float* y);

saxpy<<<static_cast<unsigned int>((n + 255) / 256), 256, 0, stream>>>(n, a, x, y);
```

On one target, set `warnings_as_errors = False` to keep the warnings but not
fail on them. To allow warnings in the whole repository, add this line to
`.bazelrc`:

```text
common --@rules_dx//config:warnings_as_errors=false
```

`copts` and `host_copts` may not hide warnings or relax device code. Analysis
fails on `-w`, `--disable-warnings`, `-Wno-*`, `--diag-suppress`,
`--expt-relaxed-constexpr`, `--use_fast_math` and the MSVC `/w`, `/W0` and
`/wd*`, also when passed on through `-Xcompiler`, `-Xcudafe` or `-Xptxas`. Fix
the code instead.

`clang_tidy` fails when code ignores a `cudaError_t`, `CUresult`,
`cublasStatus_t`, `cufftResult` or `curandStatus_t` that a call returns. It
does not see calls whose name a CUDA header replaces with a macro, such as
`cublasSaxpy`.

### GPU tests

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

A machine with a GPU declares it with three flags, for example in its `user.bazelrc`:

```text
common --@rules_dx//cuda:gpu_compute_capability=12.0
common --@rules_dx//cuda:gpu_driver=13.4
common --local_resources=gpu=1
```

- `gpu_compute_capability`: compute capability of the device, `X.Y`.
- `gpu_driver`: CUDA driver version of the machine, `X.Y`.
- `--local_resources=gpu=<n>`: number of GPU tests that run at once.

Set both `gpu_` flags or neither. Without them every GPU `cuda_test` is incompatible, so `bazel test //...` skips it.

```sh
bazel test //:saxpy_gpu_test --test_output=streamed
```

The test source implements `int dx_gpu_test_main(void)` from
`dx/gpu_check.h`. Run the kernels there, compute a CPU
reference, and record each comparison with
`dx_gpu_check(name, want, got, n, abs_tol, rel_tol)`. Pass `got = NULL`
when a kernel launch fails. Return 0.

Set `min_compute_capability` and `min_driver` on `cuda_test` to run it on a GPU. Set both.

- `gpu_archs`: required arch specs, as for `cuda_library`.
- `min_compute_capability`: lowest device compute capability, `X.Y`.
  It must be at least the lowest arch in `gpu_archs`.
- `min_driver`: lowest CUDA driver version, `X.Y`, from `13.0` to `13.4`.

The runtime version is always the pinned toolkit, 13.4.

Every GPU `cuda_test` gets the tags `requires-gpu` and `resources:gpu:1`.
It runs sandboxed and its result is cached. The declared device, the
minimums and the runtime version are inputs of the test.

Each run prints one `dx-gpu-facts: {...}` line and writes
`gpu_facts.json` to `bazel-testlogs/<package>/<name>/test.outputs/`
(as `outputs.zip` when Bazel zips undeclared outputs; pass
`--nozip_undeclared_test_outputs` for the plain file).
The file has the schema `dx.cuda.gpu_facts.v1` and records the status,
the reason, the declared versions and device, the driver, the runtime, the device
name, compute capability and memory, and every check.

| Status        | Meaning                                                                                                     | Exit code |
| ------------- | ----------------------------------------------------------------------------------------------------------- | --------- |
| `pass`        | Every recorded check is within tolerance.                                                                   | 0         |
| `fail`        | A check failed, no check ran, a declared value is missing, or the device or driver is not the declared one. | 1         |
| `unavailable` | A device is declared, but there is no GPU, no driver, or a CUDA call failed.                                | 1         |
| `unsupported` | The device or driver is below the minimum, or the runtime differs.                                          | 1         |

When the status is not `pass`, the first stderr line is
`<status>: <reason>`.

## Debug symbols

`bazel build //pkg:app.debug_symbols` gives you the `cuda_binary` to ship and its
debug symbols in separate files. Compile with `copts = ["-g"]` and set
`features = ["-strip_debug_symbols"]`. See what each file holds and how to use
it in [Debug symbols](../cc/README.md#debug-symbols).

## Toolchain

rules_dx brings the CUDA toolkit and nvcc, with the hermetic clang as the host
compiler. The build needs no CUDA install and no GPU.

### Setup

Accept the [CUDA license](#license) in the root `MODULE.bazel`:

```python
dx_licenses = use_extension("@rules_dx//core:extensions.bzl", "dx_licenses")
dx_licenses.accept(ids = ["cuda-eula"])
```

### Errors

| Message                                                                                                                                                                       | Fix                                                                             |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| `dx_cuda: the CUDA Toolkit EULA (https://docs.nvidia.com/cuda/eula/index.html) is not accepted; add dx_licenses.accept(ids = ["cuda-eula"]) to the root MODULE.bazel`         | Add the license tag to the root `MODULE.bazel`.                                 |
| `dx_licenses: unknown license id <id>; the ids are ...`                                                                                                                       | Accept `cuda-eula`.                                                             |
| `dx_cuda: gpu_archs is empty; set gpu_archs, for example gpu_archs = ["sm_89"]`                                                                                               | Set `gpu_archs`.                                                                |
| `dx_cuda: arch '<arch>' is not supported by nvcc 13.4; supported: ...`                                                                                                        | Use an arch from the list.                                                      |
| `dx_cuda: copt '<flag>' silences warnings or relaxes device code; fix the code instead`                                                                                       | Remove the flag from `copts`, `host_copts` or `cuda_copts` and fix the warning. |
| `dx_cuda: @rules_cuda//cuda:compiler is '<compiler>'; dx CUDA targets compile with nvcc only`                                                                                 | Remove the `@rules_cuda//cuda:compiler` setting.                                |
| `dx_cuda: the CUDA toolkit is not the pinned redistributable (nvcc at '<path>'); ...` or `dx_cuda: component '<name>' is not the pinned redistributable (file '<path>'); ...` | Remove your own rules_cuda `cuda.redist_json` and `cuda.toolkit` tags.          |
| `dx_cuda: the CUDA toolkit is <version>; dx CUDA targets need 13.4`                                                                                                           | Remove your own rules_cuda `cuda.redist_json` and `cuda.toolkit` tags.          |
| `dx_cuda: no nvcc toolchain for this target; dx CUDA targets build for linux_x86_64, linux_arm64, windows_x86_64, windows_arm64`                                              | Build for one of the listed platforms.                                          |

## Platforms

See the [support matrix](https://devhusdk.github.io/rules_dx/docs/support-matrix.html).

On Windows, nvcc compiles with `cl.exe` from the hermetic Visual Studio Build Tools, so you don't set `--@rules_dx//cc:compiler`. `cuda_binary` and `cuda_test` build and link everything in them with `cl.exe`. Link a `cuda_library` into a `cuda_binary` or `cuda_test`: on Windows a `cc_binary` or `cc_test` only takes one under `--@rules_dx//cc:compiler=msvc`. Accept both licenses in the root `MODULE.bazel`: `dx_licenses.accept(ids = ["cuda-eula", "visual-studio-build-tools"])`.

`bazel coverage` reports CUDA on Linux only. The host side of a `.cu` file is
reported against that `.cu` file.

## License

The CUDA Toolkit is licensed under the
[NVIDIA CUDA EULA](https://docs.nvidia.com/cuda/eula/index.html).
`dx_licenses.accept(ids = ["cuda-eula"])` accepts it for this build.
Only the root module's tag counts. Without it, fetching the CUDA redistributables fails.

Accepting the license here does not grant you one. You still need your own from NVIDIA.
