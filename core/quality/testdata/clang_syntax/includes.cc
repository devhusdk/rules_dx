#include "core/quality/testdata/clang_syntax/includes.h"

namespace {
using Value = int;
#include "core/quality/testdata/clang_syntax/doubled.inl"
#include "core/quality/testdata/clang_syntax/tripled.inc"
} // namespace

int six() { return doubled(tripled(1)); }
