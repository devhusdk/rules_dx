module probe_main;

int main(string[] args)
{
    auto copy = args[0].dup ~ "x";
    return copy.length == args[0].length + 1 ? 0 : 1;
}
