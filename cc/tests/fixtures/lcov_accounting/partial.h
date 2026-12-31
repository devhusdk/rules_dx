// Partial-coverage fixture header; declarations only, no executable lines.
#ifndef DX_CC_LCOV_ACCOUNTING_PARTIAL_H
#define DX_CC_LCOV_ACCOUNTING_PARTIAL_H

// PartialAdd returns the sum of lhs and rhs; exercised by the fixture test.
int PartialAdd(int lhs, int rhs);

// PartialClamp maps negatives to 0; both branches exercised by the test.
int PartialClamp(int value);

// PartialUntested is never called by the fixture test; its lines stay cold.
int PartialUntested(int value);

#endif
