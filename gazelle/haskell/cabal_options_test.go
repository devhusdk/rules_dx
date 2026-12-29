package haskell

import (
	"reflect"
	"testing"
)

func TestTheOptionsOfAFileComeFromItsComponent(t *testing.T) {
	for _, tc := range []struct {
		name  string
		cabal string
		file  string
		want  []string
	}{
		{"without a source folder", "executable a\n  main-is: Main.hs\n  ghc-options: -threaded\n", "demo/Main.hs", []string{"-threaded"}},
		{"with the folder as source folder", "library\n  hs-source-dirs: .\n  default-extensions: CPP\n", "demo/Demo.hs", []string{"-XCPP"}},
		{"outside the source folder", "library\n  hs-source-dirs: src\n  default-extensions: CPP\n", "demo/srcs/Demo.hs", nil},
		{"main before the folder", "library\n  default-extensions: CPP\n\nexecutable a\n  main-is: app/Main.hs\n  ghc-options: -rtsopts\n", "demo/app/Main.hs", []string{"-rtsopts"}},
		{"library before a test", "test-suite t\n  hs-source-dirs: src\n  default-extensions: GADTs\n\nlibrary\n  hs-source-dirs: src\n  default-extensions: CPP\n", "demo/src/A.hs", []string{"-XCPP"}},
		{"named module before the library", "library\n  hs-source-dirs: src\n  default-extensions: CPP\n\nexecutable a\n  hs-source-dirs: src\n  other-modules: A.B\n  default-extensions: GADTs\n", "demo/src/A/B.hs", []string{"-XGADTs"}},
		{"nested imports", "common x\n  default-extensions: CPP\n\ncommon y\n  import: x\n  default-extensions: GADTs\n\nlibrary\n  import: y\n", "demo/A.hs", []string{"-XCPP", "-XGADTs"}},
		{"conditions", "library\n  if os(windows)\n    if flag(a)\n      default-extensions: CPP\n    default-extensions: GADTs\n  elif os(linux)\n    ghc-options: -fno-cse\n  default-extensions: LambdaCase\n", "demo/A.hs", []string{"-XLambdaCase"}},
		{"warnings and optimisation", "library\n  ghc-options: -Wall -O2 -fwarn-tabs -fno-warn-orphans -fno-cse -j\n", "demo/A.hs", []string{"-fno-cse"}},
		{"preprocessor options", "library\n  default-extensions: CPP\n  cpp-options: -DFAST \"-DNAME=a b\"\n  ghc-options: -fno-cse\n", "demo/A.hs", []string{"-XCPP", "-optP-DFAST", "-optP-DNAME=a b", "-fno-cse"}},
		{"quotes", "executable a\n  main-is: Main.hs\n  ghc-options:\n    -threaded\n    \"-with-rtsopts=-N -T\"\n", "demo/Main.hs", []string{"-threaded", "-with-rtsopts=-N -T"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			pkg := cabalPackage{components: cabalComponents("demo", cabalFields(tc.cabal))}
			var got []string
			if component := pkg.componentOf(tc.file); component != nil {
				got = component.options
			}
			if !reflect.DeepEqual(got, tc.want) {
				t.Errorf("options of %s = %q, want %q", tc.file, got, tc.want)
			}
		})
	}
}
