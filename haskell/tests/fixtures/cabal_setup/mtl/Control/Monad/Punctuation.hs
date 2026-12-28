module Control.Monad.Punctuation (punctuate) where

import Data.Char (chr)

punctuate :: Int -> String -> String
punctuate mark text = text <> [chr mark]
