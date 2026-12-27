{-# LANGUAGE TemplateHaskell #-}

module Main (main) where

import Greeting.Setup (greeting, greetingEnding)
import Tools.Length (greetingSize)

main :: IO ()
main = do
  ending <- greetingEnding
  putStr (greeting <> show ($greetingSize :: Int) <> ending)
