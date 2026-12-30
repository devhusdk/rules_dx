{-# LANGUAGE CPP #-}

module Greeting.Setup (greeting, greetingEnding, greetingLength) where

#include "HsBaseConfig.h"

import Control.Monad.Punctuation (punctuate)
import Foreign.C.String (CString, withCString)
import Foreign.C.Types (CInt (..))
import Paths_greeting (getDataFileName)

foreign import ccall unsafe "greeting_punctuation"
    greetingPunctuation :: CInt

foreign import ccall unsafe "greeting_length"
    lengthOf :: CString -> IO CInt

greeting :: String
greeting = punctuate (fromIntegral greetingPunctuation) GREETING

greetingEnding :: IO String
greetingEnding = getDataFileName "ending.txt" >>= readFile

greetingLength :: IO Int
greetingLength = fromIntegral <$> withCString GREETING lengthOf
