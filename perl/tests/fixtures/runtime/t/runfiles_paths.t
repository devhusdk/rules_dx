package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

my $cwd_loaded;
BEGIN { $cwd_loaded = exists $INC{'Cwd.pm'} }

use Cwd            qw(abs_path);
use English        qw(-no_match_vars);
use File::Basename qw(dirname);
use File::Path     qw(make_path);
use FindBin;
use Test::More;

my $links = ( $ENV{DX_WINDOWS_SYMLINKS} // 'on' ) ne 'off';
plan tests => $links ? 19 : 15;

ok( !$cwd_loaded,        'a script that needs Cwd still has to load it' );
ok( !grep( {ref} @INC ), 'the library path holds only folders' );

for my $case (
    [ 'FindBin::RealBin' => $FindBin::RealBin ],
    [ 'Cwd::abs_path'    => dirname( abs_path(__FILE__) ) ],
    [ 'Cwd::realpath'    => dirname( Cwd::realpath(__FILE__) ) ],
    )
{
    my ( $name, $dir ) = @{$case};
    ok( -f "$dir/../data.txt", "$name finds a data file" );
    ok( !-e "$dir/../BUILD.bazel",
        "$name does not find a file that is not in data" );
}

my $data = "$FindBin::Bin/../data.txt";
is( !!-l $data, $links, 'a data file is a link where links are allowed' );
if ($links) {
    ok( -f readlink $data,
        'a program that copies links can read the target' );
}

ok( -e $ENV{TEST_TMPDIR}, 'the temp folder exists' );
abs_path($PROGRAM_NAME);
ok( -d _, 'abs_path keeps the file that a later file test uses' );
is( abs_path("$ENV{TEST_TMPDIR}/missing\n"),
    $OSNAME eq 'MSWin32'
    ? undef
    : abs_path( $ENV{TEST_TMPDIR} ) . "/missing\n",
    'a missing file with a line break has a path where the system allows one'
);

for my $sources ( undef, "$ENV{TEST_TMPDIR}/missing" ) {
    local $ENV{TEST_SRCDIR} = $sources;
    if ( !defined $sources ) { delete $ENV{TEST_SRCDIR} }
    is( system( $EXECUTABLE_NAME, '-MCwd', '-e', 'Cwd::abs_path(q{/})' ),
        0, 'a child perl runs without the runfiles folder' );
}

chdir $ENV{TEST_TMPDIR} or die "chdir: $OS_ERROR\n";
my $code = 'use Cwd; exit !( Cwd::realpath(shift) eq shift )';
is( system(
        $EXECUTABLE_NAME, '-e', $code,
        "$FindBin::Bin/$FindBin::Script",
        abs_path("$FindBin::Bin/$FindBin::Script")
    ),
    0,
    'a child perl in another folder keeps the path too'
);

if ($links) {
    follows_links();
}

sub follows_links {
    my $tree = abs_path( $ENV{TEST_TMPDIR} ) . '/tree';
    make_path( map {"$tree/$_"}
            qw(source/bin source/lib runfiles/_main/bin runfiles/_main/lib) );
    open my $script, '>', "$tree/source/lib/tool.pl"
        or die "open: $OS_ERROR\n";
    print {$script} <<'TOOL' or die "print: $OS_ERROR\n";
use FindBin;
print $FindBin::RealBin;
TOOL
    close $script or die "close: $OS_ERROR\n";
    for my $link (
        [ '../lib/tool.pl'           => 'source/bin/tool' ],
        [ "$tree/source/bin/tool"    => 'runfiles/_main/bin/tool' ],
        [ "$tree/source/lib/tool.pl" => 'runfiles/_main/lib/tool.pl' ],
        [ "$tree/runfiles/_main/lib/tool.pl" => 'tool' ],
        )
    {
        symlink $link->[0], "$tree/$link->[1]" or die "symlink: $OS_ERROR\n";
    }
    for my $started (qw(runfiles/_main/bin/tool tool)) {
        local $ENV{TEST_SRCDIR}    = "$tree/runfiles";
        local $ENV{TEST_WORKSPACE} = '_main';
        open my $run, q{-|}, $EXECUTABLE_NAME, "$tree/$started"
            or die "run: $OS_ERROR\n";
        my $folder = <$run>;
        close $run or die "run: $OS_ERROR\n";
        is( $folder, "$tree/runfiles/_main/lib",
            "FindBin follows the link $started to another runfile" );
    }

    my $linked = "$ENV{TEST_TMPDIR}/linked";
    symlink $ENV{TEST_SRCDIR}, $linked or die "symlink: $OS_ERROR\n";
    {
        local $ENV{TEST_SRCDIR} = $linked;
        my $same
            = 'use Cwd; chdir shift; exit !( Cwd::abs_path(q{.}) eq getcwd )';
        is( system( $EXECUTABLE_NAME, '-e', $same, $FindBin::Bin ),
            0, 'a linked runfiles folder keeps one name' );
    }
    return;
}

1;
