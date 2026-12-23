#include "rust/tests/two_frameworks.h"

int main(void) { return two_frameworks_message_length() > 0 ? 0 : 1; }
