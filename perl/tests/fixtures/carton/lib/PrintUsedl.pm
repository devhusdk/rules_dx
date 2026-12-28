package PrintUsedl;

use strict;
use warnings FATAL => 'all';

use Config qw(%Config);

our $VERSION = '0.01';

sub import {
    print 'usedl=', $Config{usedl} // 'undef', "\n" or exit 1;
    exit 0;
}

1;
