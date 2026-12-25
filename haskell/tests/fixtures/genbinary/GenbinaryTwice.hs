module GenbinaryTwice (twice) where

import GenbinaryTool (main)

twice :: IO ()
twice = main >> main
