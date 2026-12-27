module Main where

import Data.Version (showVersion)
import Paths_cabal_paths (version)

main :: IO ()
main = putStrLn (showVersion version)
