module CharBits (charBits) where

#include <limits.h>

-- | The bits in a C char, which hsc2hs reads from the C headers.
charBits :: Int
charBits = #{const CHAR_BIT}
