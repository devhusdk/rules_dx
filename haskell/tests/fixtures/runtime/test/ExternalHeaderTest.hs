{-# LANGUAGE CApiFFI #-}

module Main (main) where

import Control.Monad (unless)
import Foreign.C.Types (CInt (CInt))
import System.Exit (exitFailure)

foreign import capi unsafe "prefixed/answer.h answer" answer :: IO CInt

main :: IO ()
main = do
  result <- answer
  unless (result == 42) (putStrLn ("FAIL: answer() is " <> show result) >> exitFailure)
  putStrLn "PASS"
