int tidy_gated_value(int value);

int tidy_gated_value(int value) {
#ifdef _WIN32
  if (value) {
    return 1;
  } else {
    return 2;
  }
#else
  return value;
#endif
}
