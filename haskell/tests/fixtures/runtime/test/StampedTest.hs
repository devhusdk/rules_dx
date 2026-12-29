{-# OPTIONS_GHC -F -pgmF stamp #-}

module Main (main) where

import Control.Monad
import Stamped (fromLibrary)
import System.Exit

main :: IO ()
main = unless (fromLibrary && stamped) exitFailure
