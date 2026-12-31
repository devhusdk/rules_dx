// LCOV accounting fixture header; inline plus declarations.
#ifndef DX_CC_LCOV_ACCOUNTING_ACCOUNTING_H
#define DX_CC_LCOV_ACCOUNTING_ACCOUNTING_H

// Add returns the sum of lhs and rhs.
int Add(int lhs, int rhs);

// IsPositive reports whether value is positive.
bool IsPositive(int value);

// ClampNegative maps negatives to -1; fully covered by the fixture test.
int ClampNegative(int value);

// Double is header-executable: its LCOV DA lives on the header.
inline int Double(int value) { return value * 2; }

#endif
