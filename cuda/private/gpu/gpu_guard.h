#ifndef CUDA_PRIVATE_GPU_GPU_GUARD_H_
#define CUDA_PRIVATE_GPU_GPU_GUARD_H_

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* A probe reports progress by writing fixed-size records to its sink. The
 * parent keeps the last complete record, so after a crash it still knows how
 * far the probe got. */
typedef struct dx_gpu_probe_sink dx_gpu_probe_sink;
typedef void (*dx_gpu_probe_fn)(const dx_gpu_probe_sink *sink,
                                unsigned selector);

void dx_gpu_install_fault_handler(void);

void dx_gpu_probe_write(const dx_gpu_probe_sink *sink, const void *record,
                        size_t size);

/* Call first thing in main. When argv carries the probe flag this process is
 * a probe child: it installs the fault handler, runs probe against the pipe
 * named on the command line and returns nonzero, and main should return 0.
 * Otherwise it returns 0 without doing anything. */
int dx_gpu_probe_child(int argc, char **argv, dx_gpu_probe_fn probe);

/* On Windows this runs probe in a child copy of this executable, which only
 * inherits the report pipe and stderr, so a fault in the probe cannot take
 * down the caller. Returns 0 when the child exits cleanly, the child's exit
 * code otherwise (the NTSTATUS for an unhandled exception), or an HRESULT if
 * the child cannot be started. The last complete record lands in record.
 * Elsewhere probe runs in-process and the result is always 0. */
unsigned long dx_gpu_probe(unsigned selector, dx_gpu_probe_fn probe,
                           void *record, size_t size);

#ifdef __cplusplus
}
#endif

#endif
