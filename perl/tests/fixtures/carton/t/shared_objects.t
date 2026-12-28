package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English    qw(-no_match_vars);
use File::Temp qw(tempdir);
use IPC::Open3 qw(open3);

use Test::More tests => 1;
use Runfiles;

my $runfiles = Runfiles->create();
my $dir      = tempdir( CLEANUP => 1 );
my $carton   = $runfiles->rlocation( $ENV{CARTON} );
my $module   = $runfiles->rlocation( $ENV{PRINT_USEDL} );
( my $lib = $module ) =~ s{[/\\]PrintUsedl[.]pm\z}{}msx;

local $ENV{PERL5LIB}         = $lib;
local $ENV{PERL5OPT}         = '-MPrintUsedl';
local $ENV{PERL_CARTON_PATH} = $dir;
my $pid = open3( my $in, my $out, undef, $carton, 'version' );
close $in or die "close stdin: $OS_ERROR\n";
my $output = do { local $INPUT_RECORD_SEPARATOR = undef; <$out> };
waitpid( $pid, 0 ) == $pid or die "waitpid: $OS_ERROR\n";

like( $output, qr/\Ausedl=define\b/msx, 'carton can load shared objects' );

1;
