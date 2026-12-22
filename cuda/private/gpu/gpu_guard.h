#ifndef CUDA_PRIVATE_GPU_GPU_GUARD_H_
#define CUDA_PRIVATE_GPU_GPU_GUARD_H_

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct dx_gpu_probe_sink dx_gpu_probe_sink;
typedef void (*dx_gpu_probe_fn)(const dx_gpu_probe_sink *sink,
                                unsigned selector);

void dx_gpu_install_fault_handler(void);

void dx_gpu_probe_write(const dx_gpu_probe_sink *sink, const void *record,
                        size_t size);

int dx_gpu_ran_as_probe_child(int argc, char **argv, dx_gpu_probe_fn probe);

unsigned long dx_gpu_probe(unsigned selector, dx_gpu_probe_fn probe,
                           void *last_record, size_t size);

#ifdef __cplusplus
}
#endif

#endif
