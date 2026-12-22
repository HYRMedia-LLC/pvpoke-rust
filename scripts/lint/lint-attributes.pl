# Prints "<file>:<line>" for each Rust attribute that turns off a lint or the formatter. An attribute can have more
# than one line.
use strict;
use warnings;

local $/;
for my $file (@ARGV) {
    open my $in, '<', $file or die "$file: $!\n";
    my $code = <$in>;
    while ($code =~ /#!?\[[^\]]*?(?:(?<![.\w])(?:allow|expect)\s*\(|rustfmt\s*::\s*skip)/g) {
        my $line = 1 + (substr($code, 0, $-[0]) =~ tr/\n//);
        print "$file:$line: a lint attribute\n";
    }
}
