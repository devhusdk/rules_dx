module Main (main) where

import Greeting.Setup (greeting)

main :: IO ()
main = putStrLn greeting
