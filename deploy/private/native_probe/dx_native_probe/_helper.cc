extern "C" __attribute__((visibility("default"))) int dx_probe_add(int lhs,
                                                                   int rhs);

int dx_probe_add(int lhs, int rhs) { return lhs + rhs; }
