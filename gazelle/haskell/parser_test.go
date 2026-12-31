package haskell

import (
	"maps"
	"reflect"
	"slices"
	"testing"
)

func TestParseImports(t *testing.T) {
	src := "module Greet where\n" +
		"import Data.List (sort)\n" +
		"import qualified Data.Map as M\n" +
		"import safe \"pkg\" Util.Text\n" +
		"-- import Commented\n" +
		"{- import Block\n{- nested -} import Block2 -}\n" +
		"import Local\n"
	got := Parse([]byte(src))
	want := []string{"Data.List", "Data.Map", "Local", "Util.Text"}
	if !reflect.DeepEqual(got.Imports, want) || got.Main {
		t.Fatalf("got %+v, want imports %v and no main", got, want)
	}
}

func TestParseImportsAtLayoutColumn(t *testing.T) {
	for src, want := range map[string][]string{
		"module Lib (\n    run\n  ) where\n\n  import Data.Map (Map)\n  import qualified Util.Text as T\n\n  run = 1\n": {"Data.Map", "Util.Text"},
		"{-# LANGUAGE CPP #-}\nmodule Lib where\n#if FOO\n  import A\n#endif\n  import B\n":                             {"A", "B"},
		"module Lib where {\nimport A;\nimport B\n}\n":                                                                  {"A", "B"},
		"module Lib where { import A ; import B.C }\n":                                                                  {"A", "B.C"},
		"module Lib where\nimport A; import B\nrun = 1\n":                                                               {"A", "B"},
		"module Lib where\nimport\n  A\nimport qualified\n  B.C as C\n":                                                 {"A", "B.C"},
		"import Data.Größe (größe)\nimport Österreich\n":                                                                {"Data.Größe", "Österreich"},
		"#!/usr/bin/env runghc\n  import A\n  main = pure ()\n":                                                         {"A"},
		"Prose that says where it goes.\n\n> module Lib where\n> import A\n\nYou may import Prose.\n":                   {"A"},
		"Prose.\nimport Prose\n\\begin{code}\nmodule Lib where\nimport A\n\\end{code}\n":                                {"A"},
		"module Lib where\nimport A\nquery = [sql|\nimport Prose\n|]\n":                                                 {"A"},
		"module Lib where\nimport A\npage = [Text.Here.str|a\n-- {- \"\nimport Prose\n|]\n":                             {"A"},
		"module Lib where\nimport A\nevens = [x|x<-xs, even x]\n":                                                       {"A"},
		"module Lib where\nimport A\n{-\n> import Example\n-}\n":                                                        {"A"},
	} {
		if got := Parse([]byte(src)).Imports; !reflect.DeepEqual(got, want) {
			t.Errorf("Parse(%q).Imports = %v, want %v", src, got, want)
		}
	}
}

func TestParseModule(t *testing.T) {
	for src, want := range map[string]string{
		"module Lib.Utils where\n":                                   "Lib.Utils",
		"{-# LANGUAGE CPP #-}\nmodule A.B (\n  x,\n  y\n  ) where\n": "A.B",
		"module Data.Größe where\n":                                  "Data.Größe",
		"-- module Fake where\nmodule Real where\n":                  "Real",
		"-- module Fake where\nx = 1\n":                              "",
		"x = 1\n":                                                    "",
	} {
		if got := ParseModule([]byte(src)); got != want {
			t.Errorf("ParseModule(%q) = %q, want %q", src, got, want)
		}
	}
}

func TestDefinesMain(t *testing.T) {
	for src, want := range map[string]bool{
		"module Main where\n":                                                    true,
		"module Main (main) where\n":                                             true,
		"module Main.Utils where\nx = 1\n":                                       false,
		"module Main_ where\nx = 1\n":                                            false,
		"main :: IO ()\nmain = pure ()":                                          true,
		"module Greet where\n-- main = 1\n":                                      false,
		"module Greet where\nmainly = 1\n":                                       false,
		"module App where\nopen = \"{-\"\nmain :: IO ()\nmain = putStrLn open\n": true,
		"module App where\npair = ('\"', \"{-\")\nmain = pure ()\n":              true,
		"module App where\ngreet = \"a\\\n  \\{-\"\nmain = pure ()\n":            true,
		"module App where\nmain\n  :: IO ()\nmain\n  = pure ()\n":                true,
		"x' = 'a'\nmain = pure ()\n":                                             true,
		"module App where\n  import Data.List\n  main = pure ()\n":               true,
		"module Lib where\nrun = go\n  where\n    main = pure ()\n":              false,
		"module Lib where\n  run = go\n    where\n      main = pure ()\n":        false,
	} {
		if got := Parse([]byte(src)).Main; got != want {
			t.Errorf("Parse(%q).Main = %v, want %v", src, got, want)
		}
	}
}

func TestImportsOnlyUnderAPreprocessorConditionAreConditional(t *testing.T) {
	src := "module A where\n#if X\nimport Old\nimport Both\n#else\nimport New\nimport Both\n#endif\nimport Both\nimport Plain\n"
	got := slices.Sorted(maps.Keys(Parse([]byte(src)).Conditional))
	if want := []string{"New", "Old"}; !slices.Equal(got, want) {
		t.Errorf("Conditional = %v, want %v", got, want)
	}
}

func TestIsStdLib(t *testing.T) {
	for name, want := range map[string]bool{
		"Prelude": true, "Data.List": true, "Control.Monad.State": false, "Data.List.Split": false,
		"GHC.Generics": true, "Data.Aeson": false, "Control.Lens": false, "Util": false,
	} {
		if got := IsStdLib(name); got != want {
			t.Errorf("IsStdLib(%q) = %v, want %v", name, got, want)
		}
	}
}

func TestNaming(t *testing.T) {
	if !IsTestSource("GreetSpec.hs") || IsTestSource("Greet.hs") {
		t.Error("test source detection")
	}
	if Identity("Greet.hs") != "Greet" {
		t.Error("identity")
	}
}
