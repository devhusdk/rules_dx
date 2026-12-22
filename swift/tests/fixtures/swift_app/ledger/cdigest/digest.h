#ifndef LEDGER_CDIGEST_DIGEST_H_
#define LEDGER_CDIGEST_DIGEST_H_

#include <stdint.h>

uint32_t ledger_digest_step(uint32_t digest, uint8_t byte);

#endif
