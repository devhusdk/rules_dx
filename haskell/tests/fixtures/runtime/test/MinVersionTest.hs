{-# LANGUAGE CPP #-}

module Main (main) where

import Control.Monad (unless)
import MinVersion (libraryBase)
import System.Exit (exitFailure)

testBase :: String
#if MIN_VERSION_base(99,0,0)
testBase = "99 or newer"
#elif MIN_VERSION_base(4,0,0)
testBase = "4 or newer"
#else
testBase = "older than 4"
#endif

main :: IO ()
main =
  unless (all (== "4 or newer") [libraryBase, testBase]) $ do
    print (libraryBase, testBase)
    exitFailure
