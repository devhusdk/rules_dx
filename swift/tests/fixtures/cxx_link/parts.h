#ifndef DX_SWIFT_CXX_LINK_PARTS_H
#define DX_SWIFT_CXX_LINK_PARTS_H

#ifdef __cplusplus
extern "C" {
#endif

int sorted_first(int first, int second);
int variant_is_rejected(void);
unsigned long zlib_checksum(void);

#ifdef __cplusplus
}
#endif

#endif
