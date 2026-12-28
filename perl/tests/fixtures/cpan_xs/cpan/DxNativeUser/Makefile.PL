use strict;
use warnings FATAL => 'all';

use ExtUtils::MakeMaker qw(WriteMakefile);

our $VERSION = '1.0';

my ($dir) = grep { -e "$_/dxnative.h" } map {"$_/auto/DxNative"} @INC
    or die "dxnative.h is not in \@INC\n";

WriteMakefile(
    NAME    => 'DxNativeUser',
    VERSION => $VERSION,
    INC     => "-I$dir",
);
