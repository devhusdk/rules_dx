package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English    qw(-no_match_vars);
use File::Path qw(make_path);
use File::Temp qw(tempdir);
use IPC::Open3 qw(open3);

use Test::More;
use Runfiles;

my $check = Runfiles->create()->rlocation( $ENV{CHECK_XS} );
my $dir   = tempdir( CLEANUP => 1 );
my $hub   = "$dir/external/hub";
my $lib   = "$hub/Needs-C/lib";
my $made  = "$hub/Made-Module/lib";

sub write_file {
    my ( $file, $text ) = @_;
    open my $out, '>', $file or die "$file: $OS_ERROR\n";
    print {$out} $text or die "$file: $OS_ERROR\n";
    close $out         or die "$file: $OS_ERROR\n";
    return;
}

make_path( "$lib/Needs", $made );
write_file( "$lib/Needs/C.pm",
    "package Needs::C;\nuse XSLoader;\nXSLoader::load();\n1;\n" );
write_file( "$lib/Needs/Switch.pm",
    "package Needs::Switch;\nrequire Needs::C if !\$ENV{NEEDS_PP};\n1;\n" );
write_file( "$lib/Needs/Broken.pm",
    "package Needs::Broken;\nuse Not::Locked;\n1;\n" );

sub check {
    my ($program) = @_;
    my $report = tempdir( CLEANUP => 1 ) . '/report';
    write_file( "$dir/main.pl", $program );
    my @lines = (
        '--target'  => '//app:main',
        '--main'    => "$dir/main.pl",
        '--include' => $lib,
        '--include' => $made,
        '--xs'      => 'Needs-C',
    );
    write_file( "$dir/params", join q{}, map {"$_\n"} @lines );
    my $pid = open3( my $in, my $out, undef, $EXECUTABLE_NAME, $check,
        $report, "$dir/params" );
    close $in or die "close stdin: $OS_ERROR\n";
    my $output = do { local $INPUT_RECORD_SEPARATOR = undef; <$out> }
        // q{};
    waitpid( $pid, 0 ) == $pid or die "waitpid: $OS_ERROR\n";
    return ( $CHILD_ERROR == 0 && -e $report, $output );
}

sub passes {
    my ( $name, $program ) = @_;
    my ( $ok,   $output )  = check($program);
    ok( $ok, $name );
    is( $output, q{}, "$name: no output" );
    return;
}

sub fails {
    my ( $name, $distribution, $program ) = @_;
    my ( $ok, $output ) = check($program);
    ok( !$ok, $name );
    like(
        $output,
        qr/\AThe[ ]CPAN[ ]distribution[ ]\Q$distribution\E[ ]/msx,
        "$name: names $distribution"
    );
    return;
}

fails( 'a module that needs C code', 'Needs-C', 'use Needs::C;' );
fails( 'a module that loads one',    'Needs-C', 'use Needs::Switch;' );
fails( 'a module of a locked distribution that is not there',
    'Made-Module', 'use Made::Module;' );
fails( 'an unknown module a distribution with C code needs',
    'Needs-C', 'use Needs::Broken;' );
passes( 'a program that handles the failure', <<'PERL' );
BEGIN { eval { require Needs::C } } 1;
PERL
passes( 'a program that picks the pure-Perl version', <<'PERL' );
BEGIN { $ENV{NEEDS_PP} = 1 } use Needs::Switch;
PERL
passes( 'a program that brings its own version', <<'PERL' );
BEGIN { $INC{"Needs/C.pm"} = 1 } use Needs::C;
PERL
passes( 'a program that fails for another reason after a warning', <<'PERL' );
BEGIN { eval { require Needs::C } or warn $@; die "other" }
PERL
passes( 'a program that misses an unknown module', 'use Not::Locked;' );
passes( 'a program with a syntax error',           'my = ;' );

done_testing();

1;
