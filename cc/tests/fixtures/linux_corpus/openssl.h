// OpenSSL shape stub with declared build tools.
#ifndef DX_CC_LINUX_CORPUS_OPENSSL_H
#define DX_CC_LINUX_CORPUS_OPENSSL_H

// The canonical upstream build needs perl plus declared tools; ambient
// host-tool discovery stays rejected. This stub proves the declared-input
// C shape.
#ifdef __cplusplus
extern "C" {
#endif

int dx_openssl_version(void);
int dx_openssl_digest(const char *input, char *out_hex);

#ifdef __cplusplus
}
#endif

#endif
