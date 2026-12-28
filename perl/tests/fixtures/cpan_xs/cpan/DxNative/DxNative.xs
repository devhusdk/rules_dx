#define PERL_NO_GET_CONTEXT
#include "EXTERN.h"
#include "perl.h"
#include "XSUB.h"
#include "answer.h"

MODULE = DxNative PACKAGE = DxNative

int
answer()
    CODE:
        RETVAL = DX_ANSWER;
    OUTPUT:
        RETVAL
