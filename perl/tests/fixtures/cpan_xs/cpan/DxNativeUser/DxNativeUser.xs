#define PERL_NO_GET_CONTEXT
#include "EXTERN.h"
#include "perl.h"
#include "XSUB.h"
#include "dxnative.h"

MODULE = DxNativeUser PACKAGE = DxNativeUser

int
step()
    CODE:
        RETVAL = DX_STEP;
    OUTPUT:
        RETVAL
