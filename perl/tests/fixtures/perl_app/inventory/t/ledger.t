package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

use Test::More tests => 5;
use Inventory::Item;
use Inventory::Ledger;

use constant PEARS  => 24;
use constant APPLES => 3;

my $ledger = Inventory::Ledger->new( limit => 30 );
is( $ledger->add( Inventory::Item->new( name => 'pears', units => PEARS ) ),
    PEARS, 'add returns the new total' );
is( $ledger->count('pears'), PEARS, 'count reads the total' );
is( $ledger->count('figs'),  0,     'unknown items count zero' );

my $over_lived = eval {
    $ledger->add( Inventory::Item->new( name => 'pears', units => 7 ) );
    1;
};
is( $over_lived ? q{} : $EVAL_ERROR,
    "error: pears would exceed the limit of 30\n",
    'the limit holds'
);

$ledger->add( Inventory::Item->new( name => 'apples', units => APPLES ) );
is_deeply(
    [ $ledger->snapshot ],
    [ [ 'apples', APPLES ], [ 'pears', PEARS ] ],
    'snapshot sorts by name'
);

1;
