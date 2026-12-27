{-# LANGUAGE TemplateHaskell #-}

module Main (main) where

import Greeting.Setup (greeting, greetingLength)
import Language.Haskell.TH (integerL, litE, runIO)

main :: IO ()
main = putStrLn (greeting <> show ($(runIO greetingLength >>= litE . integerL . fromIntegral) :: Int))
