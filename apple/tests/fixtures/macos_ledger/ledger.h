#ifndef DX_APPLE_MACOS_LEDGER_LEDGER_H
#define DX_APPLE_MACOS_LEDGER_LEDGER_H

typedef struct {
  const char *name;
  long cents;
} ledger_entry;

long ledger_total(const ledger_entry *entries, int count);
const char *ledger_platform(void);

#endif
