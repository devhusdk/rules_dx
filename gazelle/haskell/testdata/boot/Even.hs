module Even where

import {-# SOURCE #-} Odd (isOdd)

isEven :: Int -> Bool
isEven n = n == 0 || isOdd (n - 1)
