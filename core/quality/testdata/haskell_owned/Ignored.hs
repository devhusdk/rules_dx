-- the plugin needs it
{-# OPTIONS_GHC -Wno-unused-imports #-}

module Ignored (answer) where

import Data.List (sort)

answer :: Int
answer = 42
  where
    reported = 1 :: Int
