package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use utf8;
use English qw(-no_match_vars);

use Test::More tests => 7;
use Report;
use Text::CSV;

use constant TWO_DOZEN => 24;
use constant THREE     => 3;

my $table = Report::units_table();
is_deeply(
    $table,
    { each => 1, pair => 2, dozen => 12, gross => 144 },
    'units.csv loads from runfiles'
);
is( Report::quantity( $table, 2, 'dozen' ), TWO_DOZEN, 'two dozen is 24' );
is( Report::quantity( $table, THREE, undef ),   THREE, 'a bare count means each' );

my $crate_lived = eval { Report::quantity( $table, 2, 'crate' ); 1 };
is( $crate_lived ? q{} : $EVAL_ERROR, "error: unknown unit: crate\n", 'unknown units fail' );

is(
    Report::render( [ 'pears', TWO_DOZEN ] ),
    "name,units\npears,24\n",
    'render writes a header and rows'
);
is(
    Report::render( [ 'figs, dried', 2 ] ),
    qq{name,units\n"figs, dried",2\n},
    'render quotes commas'
);
is( Text::CSV->backend, 'Text::CSV_PP',
    'Text::CSV runs on the pure-Perl backend' );

1;
