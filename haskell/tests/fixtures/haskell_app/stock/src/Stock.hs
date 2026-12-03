{-# LANGUAGE DerivingStrategies #-}

-- | Parses stock lists of the form @name,quantity,price@ per line.
module Stock
  ( Item (..)
  , parseItems
  , lineTotal
  , grandTotal
  , render
  , checksumOf
  , version
  ) where

import Data.Kind (Type)
import Data.List.Split (splitOn)
import Data.Word (Word32)
import Foreign.C.String (CStringLen, withCStringLen)
import Foreign.C.Types (CChar, CSize (CSize))
import Foreign.Ptr (Ptr)
import Text.Read (readMaybe)

import Stock.Version qualified as V

type Item :: Type
data Item = Item
  { itemName :: String
  , itemQty :: Int
  , itemPrice :: Int
  }
  deriving stock (Eq, Show)

foreign import ccall unsafe "stock_checksum"
  c_checksum :: Ptr CChar -> CSize -> IO Word32

-- | Parses all non-blank lines; the error names the first malformed line.
parseItems :: String -> Either String [Item]
parseItems = mapM parseLine . filter (not . null . snd) . zip [1 :: Int ..] . lines
  where
    parseLine :: (Int, String) -> Either String Item
    parseLine (n, l) = case splitOn "," l of
      [name, q, p]
        | not (null name), Just qty <- readMaybe q, Just price <- readMaybe p ->
            Right (Item name qty price)
      _ -> Left ("malformed line " <> show n)

lineTotal :: Item -> Int
lineTotal i = itemQty i * itemPrice i

grandTotal :: [Item] -> Int
grandTotal = sum . fmap lineTotal

render :: [Item] -> String
render items =
  unlines
    ([name <> " " <> show q <> " x " <> show p <> " = " <> show (q * p) | Item name q p <- items]
       <> ["total " <> show (grandTotal items)])

-- | Adler-32 checksum computed by the C library.
checksumOf :: String -> IO Word32
checksumOf s = withCStringLen s call
  where
    call :: CStringLen -> IO Word32
    call (ptr, len) = c_checksum ptr (fromIntegral len)

version :: String
version = V.version
