{-# LANGUAGE CPP #-}

module Greeting.Setup (greeting, greetingLength) where

import Control.Monad.Punctuation (punctuate)
import Foreign.C.String (CString, withCString)
import Foreign.C.Types (CInt (..))

foreign import ccall unsafe "greeting_punctuation"
    greetingPunctuation :: CInt

foreign import ccall unsafe "greeting_length"
    lengthOf :: CString -> IO CInt

greeting :: String
greeting = punctuate (fromIntegral greetingPunctuation) GREETING

greetingLength :: IO Int
greetingLength = fromIntegral <$> withCString GREETING lengthOf
