#include "go/tests/fixtures/c_archive/doubled.h"

static const int input = 21;
static const int factor = 2;

int main(void) { return DxDoubled(input) == input * factor ? 0 : 1; }
