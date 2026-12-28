{-# LANGUAGE CPP #-}

module MinVersion (libraryBase) where

-- | The version of base that the MIN_VERSION macro picked.
libraryBase :: String
#if MIN_VERSION_base(99,0,0)
libraryBase = "99 or newer"
#elif MIN_VERSION_base(4,0,0)
libraryBase = "4 or newer"
#else
libraryBase = "older than 4"
#endif
