#ifndef RUST_TESTS_FIXTURES_NATIVE_CALL_NATIVE_H_
#define RUST_TESTS_FIXTURES_NATIVE_CALL_NATIVE_H_

#include <stdint.h>

#ifndef NATIVE_CALL_OFFSET
#error "select-valued copts did not reach the native compile"
#endif

int32_t native_add(int32_t left, int32_t right);
int32_t native_div(int32_t numerator, int32_t denominator, int32_t *err);
int32_t native_offset(void);

#endif
