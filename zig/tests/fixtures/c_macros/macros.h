#ifndef ZIG_TESTS_FIXTURES_C_MACROS_MACROS_H_
#define ZIG_TESTS_FIXTURES_C_MACROS_MACROS_H_

#include <stdio.h>

#ifdef NDEBUG
enum { kAsserts = 0 };
#else
enum { kAsserts = 1 };
#endif

#ifdef _WIN32
enum { kWindows = 1 };
#else
enum { kWindows = 0 };
#endif

#ifdef __GLIBC_MINOR__
enum { kGlibcMinor = __GLIBC_MINOR__ };
#else
enum { kGlibcMinor = 0 };
#endif

enum { kPointerBytes = sizeof(void *) };

enum { kStdioBufferBytes = BUFSIZ };

#endif // ZIG_TESTS_FIXTURES_C_MACROS_MACROS_H_
