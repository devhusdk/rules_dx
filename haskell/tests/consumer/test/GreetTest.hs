module Main (main) where

import Control.Monad (unless)
import Greet (greet)
import System.Exit (exitFailure)

main :: IO ()
main = unless (greet "world" == "hello world") exitFailure
