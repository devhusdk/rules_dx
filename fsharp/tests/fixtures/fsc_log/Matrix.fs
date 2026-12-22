module FscLog.Matrix

let compute (x: int) =
#if NET10_0_OR_GREATER
    x
#else
    let unused = x + 1
    x * 2
#endif
