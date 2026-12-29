#ifndef DX_SHOUT_H
#define DX_SHOUT_H

#ifdef _WIN32
#define DX_SHOUT_EXPORT __declspec(dllexport)
#else
#define DX_SHOUT_EXPORT
#endif

DX_SHOUT_EXPORT const char *dx_shout(void);

#endif
