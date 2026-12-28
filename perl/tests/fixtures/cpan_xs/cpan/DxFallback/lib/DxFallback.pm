package DxFallback;

use strict;
use warnings FATAL => 'all';

use XSLoader;

our $VERSION = '0.01';

our $COMPILED = eval { XSLoader::load( __PACKAGE__, $VERSION ); 1 } ? 1 : 0;

1;
