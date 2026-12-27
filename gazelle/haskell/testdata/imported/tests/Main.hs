module Main (main) where

import qualified Demo.Text.Tests
import qualified Demo.WordSpec

main :: IO ()
main = Demo.Text.Tests.run >> Demo.WordSpec.main
