// ring-style C/assembly shape stub.
#ifndef DX_CC_LINUX_CORPUS_RING_H
#define DX_CC_LINUX_CORPUS_RING_H

// C plus assembly with target-platform libraries. Build scripts keep
// execution-platform tools while applications link target libs. This stub
// proves the C closure.
#ifdef __cplusplus
extern "C" {
#endif

int dx_ring_hash(const char *input, char *out_hex);
int dx_ring_asm_add(int lhs, int rhs);

#ifdef __cplusplus
}
#endif

#endif
