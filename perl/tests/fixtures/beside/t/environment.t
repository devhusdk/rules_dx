use strict;
use warnings FATAL => 'all';

our $VERSION = '1.0';

use Test::More tests => 2;

ok( $INC{'Text/Wrap.pm'},  'the target PERL5OPT applies' );
ok( $INC{'DxRunfiles.pm'}, 'and DxRunfiles still loads' );
