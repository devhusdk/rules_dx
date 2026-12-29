module Main (main) where

import System.Environment (getArgs)
import System.Exit (die)

main :: IO ()
main = do
  arguments <- getArgs
  case arguments of
    _ : input : output : _ -> do
      source <- readFile input
      writeFile output (source <> "stamped :: Bool\nstamped = True\n")
    _ -> die "expected the original, input and output paths"
