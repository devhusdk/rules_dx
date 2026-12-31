// Private header that sits in a cc_test's srcs, not in a library's hdrs.
#ifndef DX_CC_HELLO_PRIVATE_HELPER_H
#define DX_CC_HELLO_PRIVATE_HELPER_H

// Twice returns 2 * x.
static inline int Twice(int x) { return 2 * x; }

#endif
