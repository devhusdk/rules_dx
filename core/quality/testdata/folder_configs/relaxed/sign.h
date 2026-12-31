#pragma once

static inline int header_sign(int value) {
  if (value < 0) {
    return -1;
  } else {
    return 1;
  }
}
