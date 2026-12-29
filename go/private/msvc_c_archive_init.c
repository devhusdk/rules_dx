typedef void (*dx_initializer)(void);

#if defined(_MSC_VER)
#if defined(_M_ARM64)
extern void _rt0_arm64_windows_lib(void);
#define DX_GO_RUNTIME_INIT _rt0_arm64_windows_lib
#else
extern void _rt0_amd64_windows_lib(void);
#define DX_GO_RUNTIME_INIT _rt0_amd64_windows_lib
#endif
#pragma section(".CRT$XCU", read)
__declspec(allocate(".CRT$XCU")) dx_initializer dx_go_runtime_initializer =
    DX_GO_RUNTIME_INIT;
#endif
