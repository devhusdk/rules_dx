#ifndef DX_SHARED_TWICE_H
#define DX_SHARED_TWICE_H

#include "cc/tests/fixtures/shared/greet.h"

#ifdef __cplusplus
extern "C" {
#endif

DX_GREET_API int dx_greet_twice(int value);

#ifdef __cplusplus
}
#endif

#endif
