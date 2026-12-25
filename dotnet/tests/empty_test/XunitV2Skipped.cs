using System;
using Xunit;

namespace EmptyTest;

public class SkippedTests
{
    [Fact(Skip = "registered, but skipped at runtime")]
    public void IsSkipped() => throw new InvalidOperationException("a skipped test ran");
}
