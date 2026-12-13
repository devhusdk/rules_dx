#include <windows.h>

#include <minwindef.h>
#include <processenv.h>
#include <shellapi.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <wchar.h>
#include <winbase.h>
#include <wincrypt.h>

enum {
  kSha1Bytes = 20,
  kSha1HexDigits = 2 * kSha1Bytes,
  kHexRadix = 16,
  kHexLetterBase = 10,
  kPathChars = MAX_PATH * 4,
  kCodeChars = 16,
};

static int hex_value(wchar_t digit) {
  if (digit >= L'0' && digit <= L'9') {
    return digit - L'0';
  }
  if (digit >= L'a' && digit <= L'f') {
    return (digit - L'a') + kHexLetterBase;
  }
  if (digit >= L'A' && digit <= L'F') {
    return (digit - L'A') + kHexLetterBase;
  }
  return -1;
}

static void write_none(FILE *out) { (void)fputws(L"key=none\n", out); }

static void write_key(FILE *out, const wchar_t *hex) {
  BYTE hash[kSha1Bytes] = {0};
  if (wcslen(hex) != kSha1HexDigits) {
    write_none(out);
    return;
  }
  for (size_t index = 0; index < kSha1Bytes; index++) {
    int high = hex_value(hex[index * 2]);
    int low = hex_value(hex[(index * 2) + 1]);
    if (high < 0 || low < 0) {
      write_none(out);
      return;
    }
    hash[index] = (BYTE)((high * kHexRadix) + low);
  }
  HCERTSTORE store = CertOpenStore(
      CERT_STORE_PROV_SYSTEM_W, 0, 0,
      CERT_SYSTEM_STORE_CURRENT_USER | CERT_STORE_OPEN_EXISTING_FLAG, L"MY");
  if (store == NULL) {
    write_none(out);
    return;
  }
  CRYPT_HASH_BLOB blob = {sizeof(hash), hash};
  PCCERT_CONTEXT cert =
      CertFindCertificateInStore(store, X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
                                 0, CERT_FIND_SHA1_HASH, &blob, NULL);
  DWORD size = 0;
  if (cert != NULL && CertGetCertificateContextProperty(
                          cert, CERT_KEY_PROV_INFO_PROP_ID, NULL, &size)) {
    CRYPT_KEY_PROV_INFO *info = (CRYPT_KEY_PROV_INFO *)malloc(size);
    if (info != NULL && CertGetCertificateContextProperty(
                            cert, CERT_KEY_PROV_INFO_PROP_ID, info, &size)) {
      (void)fwprintf(out, L"key=%ls|%ls|%lu\n", info->pwszProvName,
                     info->pwszContainerName, (unsigned long)info->dwProvType);
    } else {
      write_none(out);
    }
    free(info);
  } else {
    write_none(out);
  }
  if (cert != NULL) {
    (void)CertFreeCertificateContext(cert);
  }
  (void)CertCloseStore(store, 0);
}

int main(void) {
  int argc = 0;
  wchar_t **argv = CommandLineToArgvW(GetCommandLineW(), &argc);
  wchar_t path[kPathChars] = {0};
  wchar_t code[kCodeChars] = {0};
  DWORD length = GetEnvironmentVariableW(
      L"DX_MSIX_ARGV_FILE", path, (DWORD)(sizeof(path) / sizeof(path[0])));
  if (argv != NULL && length > 0 && length < sizeof(path) / sizeof(path[0])) {
    FILE *out = _wfopen(path, L"a, ccs=UTF-8");
    if (out != NULL) {
      const wchar_t *sha1 = NULL;
      for (int index = 0; index < argc; index++) {
        (void)fwprintf(out, L"%ls\n", argv[index]);
        if (wcscmp(argv[index], L"/sha1") == 0 && index + 1 < argc) {
          sha1 = argv[index + 1];
        }
      }
      if (sha1 != NULL) {
        write_key(out, sha1);
      }
      (void)fputws(L"--\n", out);
      (void)fclose(out);
    }
  }
  (void)LocalFree((HLOCAL)argv);
  length = GetEnvironmentVariableW(L"DX_MSIX_ARGV_EXIT", code,
                                   (DWORD)(sizeof(code) / sizeof(code[0])));
  return length > 0 && length < sizeof(code) / sizeof(code[0]) ? _wtoi(code)
                                                               : 0;
}
