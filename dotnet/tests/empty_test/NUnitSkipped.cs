using System;
using NUnit.Framework;

namespace EmptyTest;

public class SkippedTests
{
    [Test]
    [Ignore("registered, but skipped at runtime")]
    public void IsSkipped() => throw new InvalidOperationException("a skipped test ran");
}
