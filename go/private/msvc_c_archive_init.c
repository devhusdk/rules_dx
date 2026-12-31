typedef void (*dx_initializer)(void);

#ifdef _MSC_VER
#ifdef _M_ARM64
extern void _rt0_arm64_windows_lib(void);
#define DX_GO_RUNTIME_INIT _rt0_arm64_windows_lib
#else
extern void _rt0_amd64_windows_lib(void);
#define DX_GO_RUNTIME_INIT _rt0_amd64_windows_lib
#endif
#pragma section(".CRT$XCU", read)
extern const dx_initializer dx_go_runtime_initializer;
__declspec(allocate(".CRT$XCU"))
const dx_initializer dx_go_runtime_initializer = DX_GO_RUNTIME_INIT;
#endif
