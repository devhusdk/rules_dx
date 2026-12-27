{-# LANGUAGE TemplateHaskell #-}

module Main (main) where

import Greeting.Setup (greeting)
import Tools.Length (greetingSize)

main :: IO ()
main = putStrLn (greeting <> show ($greetingSize :: Int))
