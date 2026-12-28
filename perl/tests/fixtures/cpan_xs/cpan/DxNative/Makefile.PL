use strict;
use warnings FATAL => 'all';

use English             qw(-no_match_vars);
use ExtUtils::MakeMaker qw(WriteMakefile);

our $VERSION = '1.0';
my $name    = 'DxNative';
my $include = 'dxnative.h';

open my $header, '>', $include or die "$include: $OS_ERROR\n";
print {$header} "#define DX_STEP 2\n" or die "$include: $OS_ERROR\n";
close $header                         or die "$include: $OS_ERROR\n";

sub MY::postamble {
    return <<"MAKE";
\$(OBJECT) : answer.h

answer.h : mkanswer
	\$(PERL) mkanswer >answer.h
MAKE
}

WriteMakefile(
    NAME    => $name,
    VERSION => $VERSION,
    PM      => {
        "lib/$name.pm" => "\$(INST_LIB)/$name.pm",
        $include       => "\$(INST_ARCHAUTODIR)/$include",
    },
);
