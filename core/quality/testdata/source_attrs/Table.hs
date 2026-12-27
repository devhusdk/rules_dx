{-# LANGUAGE TemplateHaskell #-}

-- | A table whose rows are the text of another source.
module Table (rows) where

import Language.Haskell.TH.Syntax (addDependentFile, lift, runIO)

-- | The text of the source with the rows.
rows :: String
rows =
  $( do
       let path = "core/quality/testdata/source_attrs/Rows.hs"
       addDependentFile path
       text <- runIO (readFile path)
       lift text
   )
