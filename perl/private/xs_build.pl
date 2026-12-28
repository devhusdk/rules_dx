package main;

use strict;
use warnings FATAL => 'all';

use Cwd            qw(getcwd);
use English        qw(-no_match_vars);
use File::Basename qw(dirname);
use File::Copy     qw(copy);
use File::Find     qw(find);
use File::Path     qw(make_path);
use File::Spec     ();
use File::Temp     qw(tempdir);
use JSON::PP       qw(decode_json);

our $VERSION = '0.01';

my $EXECUTABLE = oct '755';

# Why: a recipe of MakeMaker calls these on the PATH, which holds only the C tools.
my %RECIPE_TOOLS = (
    CHMOD => 'chmod',
    CP    => 'cp',
    MV    => 'mv',
    RM_F  => 'rm_f',
    RM_RF => 'rm_rf',
    TOUCH => 'touch',
);
my $root = getcwd();

# Why: make runs in a copy of the distribution, so a path of the execroot has to be absolute.
sub absolute {
    my ($text) = @_;
    return $text
        =~ s{(\A(?:-[IBLF]|-isystem)?|[=,])(?=(?:external|bazel-out)/)}{$1$root/}grmsx;
}

sub quoted {
    my ($word) = @_;
    return q{'} . ( $word =~ s/'/'\\''/grmsx ) . q{'};
}

sub write_script {
    my ( $path, @lines ) = @_;
    open my $out, '>', $path or die "$path: $OS_ERROR\n";
    print {$out} map {"$_\n"} '#!/bin/sh', @lines or die "$path: $OS_ERROR\n";
    close $out or die "$path: $OS_ERROR\n";
    chmod $EXECUTABLE, $path or die "$path: $OS_ERROR\n";
    return;
}

sub write_tool {
    my ( $path, $tool, $work ) = @_;
    my $env   = $tool->{env};
    my @words = (
        $tool->{path} =~ m{/}msx ? absolute( $tool->{path} ) : $tool->{path},
        map( { absolute($_) } @{ $tool->{flags} } ),
    );
    write_script(
        $path,
        map( {"export $_=${ \ quoted( absolute( $env->{$_} ) ) }"}
            sort keys %{$env} ),
        'exec '
            . join( q{ }, map { quoted($_) } @words )
            . qq{ "\$\@" -ffile-prefix-map=$work=. -ffile-prefix-map=$root=.},
    );
    return;
}

sub run {
    my (@command) = @_;
    my $log       = File::Spec->catfile( $ENV{HOME}, 'log' );
    my $pid       = fork // die "fork: $OS_ERROR\n";
    if ( !$pid ) {
        open STDIN,  '<',  File::Spec->devnull or die "stdin: $OS_ERROR\n";
        open STDOUT, '>>', $log                or die "$log: $OS_ERROR\n";
        open STDERR, '>&', \*STDOUT            or die "stderr: $OS_ERROR\n";
        exec { $command[0] } @command or die "$command[0]: $OS_ERROR\n";
    }
    waitpid( $pid, 0 ) == $pid or die "waitpid: $OS_ERROR\n";
    return if !$CHILD_ERROR;
    fail("@command exited with status $CHILD_ERROR.");
    return;
}

sub fail {
    my ($why) = @_;
    chdir $root or die "$root: $OS_ERROR\n";
    my $log = File::Spec->catfile( $ENV{HOME}, 'log' );
    open my $in, '<', $log or die "$log: $OS_ERROR\n";
    print {*STDERR} <$in> or die "stderr: $OS_ERROR\n";
    close $in             or die "$log: $OS_ERROR\n";
    die "$why\n";
}

sub install {
    my ( $from, $to ) = @_;
    make_path( dirname($to) );
    copy( $from, $to ) or die "$to: $OS_ERROR\n";
    return;
}

sub install_tree {
    my ( $from, $to ) = @_;
    make_path($to);
    return if !-d $from;
    find(
        {   no_chdir => 1,
            wanted   => sub {
                my $path = $File::Find::name;
                return if !-f $path || $path =~ m{/[.]exists\z|[.]bs\z}msx;
                install(
                    $path,
                    File::Spec->catfile(
                        $to, File::Spec->abs2rel( $path, $from )
                    )
                );
            },
        },
        $from,
    );
    return;
}

my ($config_path) = @ARGV;
open my $in, '<', $config_path or die "$config_path: $OS_ERROR\n";
my $config = decode_json(
    do { local $INPUT_RECORD_SEPARATOR = undef; <$in> }
);
close $in or die "$config_path: $OS_ERROR\n";

my $temp = tempdir( CLEANUP => 1 );
my ( $work, $tools ) = map { File::Spec->catdir( $temp, $_ ) } qw(src tools);
make_path( $work, $tools );
while ( my ( $name, $path ) = each %{ $config->{files} } ) {
    install( $path, File::Spec->catfile( $work, $name ) );
}
my ( $cc, $ld ) = map { File::Spec->catfile( $tools, $_ ) } qw(cc ld);
write_tool( $cc, $config->{cc}, $work );
write_tool( $ld, $config->{ld}, $work );
my $echo = <<'SH';
echo "$@"
SH
my %builtins = ( echo => $echo, false => 'exit 1', true => 'exit 0' );
for my $name ( sort keys %builtins ) {
    write_script( File::Spec->catfile( $tools, $name ), $builtins{$name} );
}
my $make = absolute( $config->{make} );

# Why: Bazel sets these on macOS from the Xcode environment of the C toolchain.
my %xcode = map { $_ => $ENV{$_} }
    grep { defined $ENV{$_} } qw(DEVELOPER_DIR SDKROOT);

local %ENV = (
    %xcode,
    CC       => $cc,
    HOME     => $temp,
    LC_ALL   => 'C',
    LD       => $ld,
    MAKE     => $make,
    PATH     => $tools,
    PERL5LIB =>
        join( q{:}, map {"$root/$_"} grep {-d} @{ $config->{includes} } ),
    PERL_HASH_SEED      => 0,
    PERL_MM_USE_DEFAULT => 1,
    TMPDIR              => $temp,
);
chdir $work or die "$work: $OS_ERROR\n";
run( $EXECUTABLE_NAME, 'Makefile.PL', "CC=$cc", "LD=$ld",
    "LDDLFLAGS=$config->{lddlflags}",
    'INSTALLMAN1DIR=none', 'INSTALLMAN3DIR=none', );
if ( !-f 'Makefile' ) {
    fail('Makefile.PL wrote no Makefile.');
}
run( $make,
    map {"$_=\$(ABSPERLRUN) -MExtUtils::Command -e $RECIPE_TOOLS{$_} --"}
    sort keys %RECIPE_TOOLS );
chdir $root or die "$root: $OS_ERROR\n";

for my $part (qw(lib arch)) {
    install_tree(
        File::Spec->catdir( $work, 'blib', $part ),
        File::Spec->catdir( $config->{out}, $part ),
    );
}
