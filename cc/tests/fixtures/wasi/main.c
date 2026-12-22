#include <stdio.h>

#include "cc/tests/fixtures/wasi/area.h"

enum { WIDTH = 6, HEIGHT = 7 };

int main(void) { return printf("%d\n", Area(WIDTH, HEIGHT)) < 0; }
