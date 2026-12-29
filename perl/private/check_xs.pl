package main;

use strict;
use warnings FATAL => 'all';

use English    qw(-no_match_vars);
use IPC::Open3 qw(open3);

our $VERSION = '0.01';

my $MODULE       = qr/(?<module>[\w:]+)/msx;
my @NOT_COMPILED = (
    qr/\QCan't locate loadable object for module \E$MODULE/msx,
    qr/\QCan't load module \E$MODULE\Q, dynamic loading not available\E/msx,
    qr/\QCan't load '\E[^']*\Q' for module \E$MODULE/msx,
    qr/^$MODULE\Q object version \E\S+\Q does not match\E/msx,
);

my $TRAILER = qr/^(?:\QCompilation failed\E|\QBEGIN failed\E|\s|\z)/msx;

my ( $report, $params ) = @ARGV;
my %options = map { $_ => [] } qw(--target --main --include --option --xs);
open my $in, '<', $params or die "$params: $OS_ERROR\n";
chomp( my @lines = <$in> );
close $in or die "$params: $OS_ERROR\n";
while ( my ( $name, $value ) = splice @lines, 0, 2 ) {
    push @{ $options{$name} }, $value;
}
my %xs = map { $_ => 1 } @{ $options{'--xs'} };

sub distribution_of {
    my ($path) = @_;
    return $path =~ m{(?:\A|/)external/[^/]+/([^/]+)}msx ? $1 : undef;
}

# Why: a module that falls back can print the same error as a warning, so only the error that ended the program counts.
sub fatal_error {
    my ($text) = @_;
    my @lines  = split /^/msx, $text;
    my ($start)
        = grep { $lines[$_] =~ /Can't[ ]lo|[ ]object[ ]version[ ]/msx }
        reverse 0 .. $#lines;
    return q{} if !defined $start;
    my $error  = join q{}, @lines[ $start .. $#lines ];
    my ($rest) = $error =~ /\A.*?[ ]at[ ]\S+[ ]line[ ]\d+[.]?$(.*)\z/msx;
    my @others
        = defined $rest
        ? grep { !/$TRAILER/msx } split /\n/msx, $rest
        : $error;
    return q{} if @others;
    return $error;
}

sub raised_in {
    my ($error) = @_;
    my $distribution
        = $error =~ /[ ]at[ ](\S+)[ ]line[ ]\d+[.]$/msx
        ? distribution_of($1)
        : undef;
    return
        defined $distribution && $xs{$distribution} ? $distribution : undef;
}

sub not_compiled {
    my ($error) = @_;
    for my $pattern (@NOT_COMPILED) {
        next if $error !~ $pattern;
        my $file
            = join( q{/}, split /::/msx, $LAST_PAREN_MATCH{module} ) . '.pm';
        for my $dir ( @{ $options{'--include'} } ) {
            return distribution_of($dir) if -e "$dir/$file";
        }
        return raised_in($error);
    }
    return;
}

sub not_there {
    my ($error) = @_;
    my ($file)  = $error =~ /^\QCan't locate \E(\S+)[.]pm[ ]in[ ][@]INC/msx
        or return;
    my $name = join q{-}, split m{/}msx, $file;
    for my $dir ( @{ $options{'--include'} } ) {
        my $distribution = distribution_of($dir) // next;
        return $distribution if $distribution eq $name;
    }
    return raised_in($error);
}

my @includes = map {"-I$_"} @{ $options{'--include'} };
my $pid
    = open3( my $stdin, my $stdout, undef, $EXECUTABLE_NAME,
    @{ $options{'--option'} },
    @includes, '-c', $options{'--main'}[0] );
close $stdin or die "close stdin: $OS_ERROR\n";
my $output = do { local $INPUT_RECORD_SEPARATOR = undef; <$stdout> }
    // q{};
waitpid( $pid, 0 ) == $pid or die "waitpid: $OS_ERROR\n";
$output =~ s/\r\n/\n/gmsx;

my $fatal        = $CHILD_ERROR ? fatal_error($output) : q{};
my $distribution = not_compiled($fatal) // not_there($fatal);
if ( defined $distribution ) {
    my $why
        = $xs{$distribution}
        ? 'has C code (XS), which dx did not compile for this build'
        : 'makes its modules in Makefile.PL, which dx did not run';
    my ($error) = split /\n|[ ][(]/msx, $fatal;
    my $flag
        = $error =~ /dynamic[ ]loading[ ]not[ ]available/msx
        ? "\n--\@rules_dx//perl:xs=True, the default, gives a Perl that can load it."
        : q{};
    die
        "The CPAN distribution $distribution $why, and $options{'--target'}[0] does not start without it.\n$error$flag\n";
}

open my $out, '>', $report or die "$report: $OS_ERROR\n";
close $out or die "$report: $OS_ERROR\n";

1;
