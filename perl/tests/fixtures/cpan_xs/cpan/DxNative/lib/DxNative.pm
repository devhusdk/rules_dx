package DxNative;

use strict;
use warnings FATAL => 'all';

use XSLoader ();

our $VERSION = '1.0';

XSLoader::load( __PACKAGE__, $VERSION );

1;
