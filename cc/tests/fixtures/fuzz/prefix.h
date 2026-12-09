#ifndef CC_TESTS_FIXTURES_FUZZ_PREFIX_H_
#define CC_TESTS_FIXTURES_FUZZ_PREFIX_H_

#include <cstddef>
#include <cstdint>

bool has_fuz_prefix(const uint8_t *data, size_t size);

#endif
