#include <stdio.h>

int greet(const char *name);

int greet(const char *name) {
  printf("hello %s\n", name);
  return 0;
}
