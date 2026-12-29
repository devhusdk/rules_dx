{-# OPTIONS_GHC -F -pgmF stamp #-}

module Main (main) where

import Control.Monad (unless)
import Stamped (fromLibrary)
import System.Exit (exitFailure)

main :: IO ()
main = unless (fromLibrary && stamped) exitFailure
