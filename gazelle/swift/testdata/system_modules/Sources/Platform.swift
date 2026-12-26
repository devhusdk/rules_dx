#if canImport(Glibc)
import Glibc
import CUUID
#elseif canImport(CRT)
import CRT
import WinSDK
import ucrt
import vcruntime
#elseif canImport(WASILibc)
import WASILibc
#elseif canImport(Bionic)
import Bionic
#elseif canImport(Android)
import Android
#elseif canImport(os)
import os
import ObjectiveC
#if canImport(C.os.lock)
internal import C.os.lock
#endif
#endif
import CxxStdlib
import Distributed
import FoundationInternationalization
import _Builtin_stdint
