using System;
using NUnit.Framework;

namespace ExitTest;

public class ExitingTests
{
    [Test]
    public void Exits() => Environment.Exit(0);
}
