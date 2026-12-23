use strict;
use warnings FATAL => 'all';

use Test::More tests => 1;
use Greet;

is( Greet::greet('world'), 'goodbye world', 'failing_case' );
