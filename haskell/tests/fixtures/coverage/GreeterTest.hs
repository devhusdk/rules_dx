module Main (main) where

import Control.Monad (unless)
import Greeter (greet)
import System.Exit (exitFailure)

main :: IO ()
main = unless (greet "dx" == "hello dx") exitFailure
