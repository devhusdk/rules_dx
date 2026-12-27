module Tools.Length (greetingSize) where

import Greeting.Setup (greetingLength)
import Language.Haskell.TH (Exp, Q, integerL, litE, runIO)

greetingSize :: Q Exp
greetingSize = runIO greetingLength >>= litE . integerL . fromIntegral
