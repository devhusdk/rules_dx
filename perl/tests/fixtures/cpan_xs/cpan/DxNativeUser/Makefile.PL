use strict;
use warnings;

use ExtUtils::MakeMaker qw(WriteMakefile);

my ($dir) = grep { -e "$_/dxnative.h" } map {"$_/auto/DxNative"} @INC
    or die "dxnative.h is not in \@INC\n";

WriteMakefile(
    NAME    => 'DxNativeUser',
    VERSION => '1.0',
    INC     => "-I$dir",
);
