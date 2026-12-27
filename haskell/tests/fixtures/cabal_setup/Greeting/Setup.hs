{-# LANGUAGE CPP #-}

module Greeting.Setup (greeting, greetingLength) where

import Data.Char (chr)
import Foreign.C.String (CString, withCString)
import Foreign.C.Types (CInt (..))

foreign import ccall unsafe "greeting_punctuation"
    greetingPunctuation :: CInt

foreign import ccall unsafe "greeting_length"
    lengthOf :: CString -> IO CInt

greeting :: String
greeting = GREETING ++ [chr (fromIntegral greetingPunctuation)]

greetingLength :: IO Int
greetingLength = fromIntegral <$> withCString GREETING lengthOf
