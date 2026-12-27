package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);
use File::Spec;
use IPC::Open3 qw(open3);

use Test::More tests => 3;
use Runfiles;

sub same_path {
    my ($path) = @_;
    my $canon = File::Spec->canonpath($path);
    return $OSNAME eq 'MSWin32' ? lc $canon : $canon;
}

is( same_path( $ENV{RUNFILES_DIR} ),
    same_path( $ENV{TEST_SRCDIR} ),
    'perl_test runs from its runfiles tree'
);

my $probe     = Runfiles->create()->rlocation( $ENV{PROBE_BIN} );
my $mf        = $ENV{RUNFILES_MANIFEST_FILE};
my %child_env = %ENV;
if ( $OSNAME eq 'MSWin32' && defined $mf && -e $mf ) {
    $child_env{RUNFILES_MANIFEST_FILE} = $mf =~ s{/}{\\}gmsxr;
    delete $child_env{RUNFILES_DIR};
}
local %ENV = %child_env;
my $pid = open3( my $in, my $out, undef, $probe );
close $in or die "close stdin: $OS_ERROR\n";
binmode $out, ':crlf' or die "binmode: $OS_ERROR\n";
my $output = do { local $INPUT_RECORD_SEPARATOR = undef; <$out> };
close $out or die "close stdout: $OS_ERROR\n";
waitpid $pid, 0 or die "waitpid: $OS_ERROR\n";
my $status = $CHILD_ERROR;

is( $status, 0, 'perl_binary launcher exits 0' );
like(
    $output,
    qr/\Aperl[ ]5[.]\d+[.]\d+[ ]at[ ]/msx,
    'perl_binary prints the toolchain version'
);

1;
