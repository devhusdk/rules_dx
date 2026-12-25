use strict;
use warnings FATAL => 'all';

use English qw(-no_match_vars);

system( $EXECUTABLE_NAME, '-MTest::More', '-e', '1' ) == 0
  or die "a child that loads Test::More exited with $CHILD_ERROR\n";
