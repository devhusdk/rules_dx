#ifndef CC_TESTS_FIXTURES_WARNINGS_DEPRECATED_HPP_
#define CC_TESTS_FIXTURES_WARNINGS_DEPRECATED_HPP_

[[deprecated("use DxNew")]] int DxOld();
inline int DxCallsOld() { return DxOld(); }

#endif
