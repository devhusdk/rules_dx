#pragma once

#include "legacy/nested.h"

inline int warned() {
  int unused;
  return nested();
}
