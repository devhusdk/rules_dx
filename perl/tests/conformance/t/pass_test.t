use strict;
use warnings FATAL => 'all';

use Test::More tests => 1;
use Greet;

is( Greet::greet('world'), 'hello world', 'passing_case' );
