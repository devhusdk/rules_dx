#ifdef _MSVC_LANG
#define CXX_STANDARD _MSVC_LANG
#else
#define CXX_STANDARD __cplusplus
#endif

#if CXX_STANDARD != 202002L
#error "C++ sources do not compile as C++20"
#endif

#ifdef __is_identifier
#if __is_identifier(typeof)
#error "C++ sources compile without the GNU extensions"
#endif
#endif

int main() { return 0; }
