using System;
using Xunit;

namespace ExitTest;

public class ExitingTests
{
    [Fact]
    public void Exits() => Environment.Exit(0);
}
