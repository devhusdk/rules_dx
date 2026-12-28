use strict;
use warnings;

use ExtUtils::MakeMaker qw(WriteMakefile);

open my $header, '>', 'dxnative.h' or die "dxnative.h: $!\n";
print {$header} "#define DX_STEP 2\n" or die "dxnative.h: $!\n";
close $header or die "dxnative.h: $!\n";

sub MY::postamble {
    return <<'MAKE';
$(OBJECT) : answer.h

answer.h : mkanswer
	$(PERL) mkanswer >answer.h
MAKE
}

WriteMakefile(
    NAME    => 'DxNative',
    VERSION => '1.0',
    PM      => {
        'lib/DxNative.pm' => '$(INST_LIB)/DxNative.pm',
        'dxnative.h'      => '$(INST_ARCHAUTODIR)/dxnative.h',
    },
);
