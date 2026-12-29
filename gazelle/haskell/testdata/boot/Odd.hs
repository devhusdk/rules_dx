module Odd where

import Even (isEven)

isOdd :: Int -> Bool
isOdd n = n /= 0 && isEven (n - 1)
