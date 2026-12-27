module App.Version (text) where

import Data.Version (showVersion)
import Paths_app_core (version)

text :: String
text = showVersion version
