module App (text) where

import Data.Version (showVersion)
import Paths_app (version)

text :: String
text = showVersion version
