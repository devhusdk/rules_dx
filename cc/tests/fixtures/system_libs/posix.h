#ifndef CC_TESTS_FIXTURES_SYSTEM_LIBS_POSIX_H_
#define CC_TESTS_FIXTURES_SYSTEM_LIBS_POSIX_H_

#include <stdbool.h>

bool detaches_itself(void);
bool opens_itself(void);
bool misses_shared_memory(void);

#endif // CC_TESTS_FIXTURES_SYSTEM_LIBS_POSIX_H_
