// Seed C lint fixture.
#include <stdio.h>

static int check(int value) {
  printf("check %d\n", value);
  return value;
}

int main(void) { return check(0); }
