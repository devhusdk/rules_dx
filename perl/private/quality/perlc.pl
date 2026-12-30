package main;

use strict;
use warnings FATAL => 'all';

use Cwd            qw(getcwd);
use English        qw(-no_match_vars);
use File::Basename qw(dirname);
use File::Copy     qw(copy);
use File::Path     qw(make_path);
use File::Spec     ();
use File::Temp     ();
use IPC::Open3     qw(open3);

our $VERSION = '0.01';

my %options
    = map { $_ => [] } qw(--log --status --include --option --input --source);
my ($params) = @ARGV;
open my $in, '<', $params or die "$params: $OS_ERROR\n";
chomp( my @lines = <$in> );
close $in or die "$params: $OS_ERROR\n";
while ( my ( $name, $value ) = splice @lines, 0, 2 ) {
    push @{ $options{$name} }, $value;
}

my $execroot = getcwd();
my $scratch  = File::Temp->newdir;
my $seeder   = File::Temp->newdir;

sub write_file {
    my ( $path, $text ) = @_;
    open my $out, '>:raw', $path or die "$path: $OS_ERROR\n";
    print {$out} $text or die "$path: $OS_ERROR\n";
    close $out         or die "$path: $OS_ERROR\n";
    return;
}

# Why: perl -c compiles a module as the main file, so a module that uses it back would load it again and report each sub as redefined.
write_file( "$seeder/DxPerlcSeed.pm", <<'PERL' );
package DxPerlcSeed;
sub import { shift; $INC{$_} = __FILE__ for @_; return; }
1;
PERL

sub copy_inputs {
    for my $path ( @{ $options{'--input'} } ) {
        my $copied = "$scratch/$path";
        make_path( dirname($copied) );
        copy( $path, $copied ) or die "$path: $OS_ERROR\n";
    }
    return;
}

sub include_path {
    my ($include) = @_;
    return $include if $include !~ m{(?:\A|/)external/}msx;
    return File::Spec->rel2abs( $include, $execroot );
}

sub module_names {
    my ($source) = @_;
    return if $source !~ /[.]pm\z/msx;
    my @names;
    for my $include ( @{ $options{'--include'} } ) {
        if ( $include eq q{.} ) {
            push @names, $source;
        }
        elsif ( index( $source, "$include/" ) == 0 ) {
            push @names, substr $source, 1 + length $include;
        }
    }
    return @names;
}

sub taint_switches {
    my ($source) = @_;
    open my $file, '<', $source or die "$source: $OS_ERROR\n";
    my $first = <$file> // q{};
    close $file or die "$source: $OS_ERROR\n";
    return $first =~ /\A[#]!.*perl.*?\s-[[:alpha:]]*([Tt])/msx ? "-$1" : ();
}

sub without_roots {
    my ($text) = @_;
    for my $root ( "$scratch", $execroot ) {
        ( my $forward = $root ) =~ tr{\\}{/};
        $text =~ s{(?:\Q$root\E|\Q$forward\E)[/\\]}{}gmsx;
    }
    return $text;
}

sub compile {
    my ($source) = @_;
    my @seed     = module_names($source);
    my @command  = (
        $EXECUTABLE_NAME,
        @{ $options{'--option'} },
        taint_switches($source),
        ( map { '-I' . include_path($_) } @{ $options{'--include'} } ),
        ( @seed ? ( "-I$seeder", '-mDxPerlcSeed=' . join q{,}, @seed ) : () ),
        '-c',
        $source,
    );
    my $pid = open3( my $stdin, my $stdout, undef, @command );
    close $stdin or die "close stdin: $OS_ERROR\n";
    my $output = do { local $INPUT_RECORD_SEPARATOR = undef; <$stdout> }
        // q{};
    waitpid( $pid, 0 ) == $pid or die "waitpid: $OS_ERROR\n";
    my $failed = $CHILD_ERROR ? 1 : 0;
    $output =~ s/\r\n/\n/gmsx;
    return ( $failed, without_roots($output) );
}

copy_inputs();
chdir "$scratch" or die "$scratch: $OS_ERROR\n";
my $status = 0;
my $log    = q{};
for my $source ( @{ $options{'--source'} } ) {
    my ( $failed, $output ) = compile($source);
    $status ||= $failed;
    $log .= "dx-perlc: $failed $source\n$output\n";
}

# Why: Windows does not remove the current folder.
chdir $execroot or die "$execroot: $OS_ERROR\n";
write_file( $options{'--log'}[0],    $log );
write_file( $options{'--status'}[0], $status );

1;
