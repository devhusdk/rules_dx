module Main (main) where

import CharBits (charBits)
import Control.Monad (unless)
import System.Exit (exitFailure)

main :: IO ()
main = do
  unless (charBits == 8) (putStrLn ("FAIL: CHAR_BIT is " <> show charBits) >> exitFailure)
  putStrLn "PASS"
