#include <limits.h>

#if CONFIGURE_GLIBC_MINOR != __GLIBC_MINOR__
#error "configure used the headers of another C library"
#endif

int greeting_punctuation(void) { return '!'; }
