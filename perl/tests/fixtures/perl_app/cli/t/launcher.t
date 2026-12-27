package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English    qw(-no_match_vars);
use IPC::Open3 qw(open3);

use Test::More tests => 4;
use Runfiles;

use constant EXIT_SHIFT => 8;

my $stockctl = Runfiles->create()->rlocation( $ENV{STOCKCTL} );
my $limit    = $ENV{WANT_LIMIT};

my $mf        = $ENV{RUNFILES_MANIFEST_FILE};
my %child_env = %ENV;
if ( $OSNAME eq 'MSWin32' && defined $mf && -e $mf ) {
    $child_env{RUNFILES_MANIFEST_FILE} = $mf =~ s{/}{\\}gmsxr;
    delete $child_env{RUNFILES_DIR};
}

sub stockctl {
    my (@args) = @_;
    local %ENV = %child_env;
    my $pid = open3( my $in, my $out, undef, $stockctl, @args );
    close $in or die "close stdin: $OS_ERROR\n";
    binmode $out, ':crlf' or die "binmode: $OS_ERROR\n";
    local $INPUT_RECORD_SEPARATOR = undef;
    my $output = <$out>;
    close $out or die "close stdout: $OS_ERROR\n";
    waitpid $pid, 0 or die "waitpid: $OS_ERROR\n";
    return ( $CHILD_ERROR >> EXIT_SHIFT, $output );
}

is_deeply(
    [ stockctl( 'add 2 dozen pears', 'count pears' ) ],
    [ 0, "24\n24\nname,units\npears,24\n" ],
    'add and count'
);
is_deeply(
    [ stockctl() ],
    [ 0, "name,units\n" ],
    'no commands prints an empty report'
);
is_deeply(
    [ stockctl('add 13 dozen pears') ],
    [ 1, "error: pears would exceed the limit of $limit\n" ],
    "the limit is $limit"
);
is_deeply(
    [ stockctl('sell pears') ],
    [ 1, "error: unknown command: sell pears\n" ],
    'unknown commands fail'
);

1;
