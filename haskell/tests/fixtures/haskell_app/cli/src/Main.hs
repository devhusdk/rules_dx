module Main (main) where

import Cli (run)
import System.Exit (ExitCode (ExitFailure, ExitSuccess), exitWith)
import System.IO (hPutStr, stderr)

main :: IO ()
main = do
  input <- getContents
  let (code, out, err) = run input
  putStr out
  hPutStr stderr err
  exitWith (if code == 0 then ExitSuccess else ExitFailure code)
