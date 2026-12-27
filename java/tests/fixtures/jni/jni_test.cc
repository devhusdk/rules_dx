#include <jni.h>

int main() { return sizeof(jint) == sizeof(jfloat) ? 0 : 1; }
