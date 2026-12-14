#include <stdio.h>

#include "ledger.h"

enum { TEA_CENTS = 450, BREAD_CENTS = 325, JAM_CENTS = 600 };

int main(void) {
  ledger_entry entries[] = {
      {"tea", TEA_CENTS}, {"bread", BREAD_CENTS}, {"jam", JAM_CENTS}};
  printf("%s 3 entries %ld cents\n", ledger_platform(),
         ledger_total(entries, 3));
  return 0;
}
