#include "stamped.h"

#ifdef __cplusplus
extern "C" {
#endif
enum { kDxStampedValue = 42 };
int dx_stamped_value(void) { return kDxStampedValue; }
#ifdef __cplusplus
}
#endif
