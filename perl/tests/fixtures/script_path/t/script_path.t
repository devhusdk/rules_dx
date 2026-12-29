use strict;
use warnings FATAL => 'all';
use Test::More tests => 1;

our $VERSION = '1.0';

is( __FILE__,
    'perl/tests/fixtures/script_path/t/script_path.t',
    'the script is named from the workspace root'
);
