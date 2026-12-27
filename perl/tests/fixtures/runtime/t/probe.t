package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use Cwd           qw(realpath);
use English       qw(-no_match_vars);
use File::Compare qw(compare);

use Test::More tests => 6;
use DxProbe;
use Runfiles;

my $runfiles = Runfiles->create();
my $perl     = DxProbe::interpreter();

unlike( $perl, qr{\A/(?:usr|bin|opt)/}msx,
    "interpreter is not a host perl: $perl" );
my $toolchain_perl = $runfiles->rlocation( $ENV{TOOLCHAIN_PERL} );
if ( $OSNAME eq 'MSWin32' ) {
    is( compare( $perl, $toolchain_perl ),
        0, "interpreter is the rules_perl toolchain's runfiles copy: $perl" );
}
else {
    is( realpath($perl),
        realpath($toolchain_perl),
        "interpreter comes from the rules_perl toolchain: $perl"
    );
}

SKIP: {
    if ( $OSNAME eq 'MSWin32' ) {
        skip 'Strawberry perl pins its own version on Windows', 1;
    }
    like( DxProbe::version(), qr/\A5[.]\d+[.]/msx, 'runtime is perl 5' );
}

my $module = $INC{'DxProbe.pm'};
my $status = system $perl, '-c', $module;
is( $status, 0, "perl -c compiles $module" );

my $data = $runfiles->rlocation( $ENV{DATA_FILE} );
is( DxProbe::read_text($data),
    "Hello from dx perl\n",
    'data.txt resolves through runfiles'
);

use_ok('Pod::Usage');

1;
