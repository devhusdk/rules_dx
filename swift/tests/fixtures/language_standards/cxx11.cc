#if defined(_MSC_VER) && !defined(__clang__)
#define CXX_STANDARD 201103L
#else
#define CXX_STANDARD __cplusplus
#endif

#if CXX_STANDARD != 201103L
#error "C++ sources do not compile as C++11"
#endif

int main() { return 0; }
