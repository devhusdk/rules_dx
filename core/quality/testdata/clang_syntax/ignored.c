#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-variable" // the plugin needs it
int hushed_by_clang(void) {
  int hushed_value = 1;
  return 0;
}
#pragma clang diagnostic pop

#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-variable" // the plugin needs it
int hushed_by_gcc(void) {
  int hushed_value = 1;
  return 0;
}
#pragma GCC diagnostic pop

int reported(void) {
  int reported_value = 1;
  return 0;
}
