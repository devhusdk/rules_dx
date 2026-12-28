package DxNativeUser;

use strict;
use warnings FATAL => 'all';

use DxNative ();
use XSLoader ();

our $VERSION = '1.0';

XSLoader::load( __PACKAGE__, $VERSION );

sub sum {
    return DxNative::answer() + step();
}

1;
