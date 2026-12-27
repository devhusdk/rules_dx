package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);
use POSIX   ();
use Test::More;

my $child = fork // die "cannot fork: $OS_ERROR\n";
if ( $child == 0 ) {
    pass('a test in a child that skips its END blocks');
    POSIX::_exit(0);
}
waitpid( $child, 0 ) == $child or die "cannot wait: $OS_ERROR\n";
$CHILD_ERROR == 0
    or die "the forked child ended with $CHILD_ERROR\n";

1;
