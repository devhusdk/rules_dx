package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

use Test::More tests => 4;
use Inventory::Item;

use constant PEARS => 24;

my $item = Inventory::Item->new( name => 'pears', units => PEARS );
is( $item->name,  'pears', 'keeps the name' );
is( $item->units, PEARS,   'keeps the units' );

my $zero_lived
    = eval { Inventory::Item->new( name => 'pears', units => 0 ); 1 };
is( $zero_lived ? q{} : $EVAL_ERROR,
    "error: pears needs a positive whole number of units\n",
    'rejects zero units'
);

my $nameless_lived = eval { Inventory::Item->new( units => 1 ); 1 };
is( $nameless_lived ? q{} : $EVAL_ERROR,
    "error: an item needs a name\n",
    'rejects a missing name'
);

1;
