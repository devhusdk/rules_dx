#include <stdlib.h>

int *c_only_value(void);

int *c_only_value(void) {
  int *value = malloc(sizeof(int));
  return value;
}
