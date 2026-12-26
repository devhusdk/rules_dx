using Xunit;

namespace EmptyTest;

public class EmptyFixture
{
    public static void NotATest() => Assert.Fail("a method without an attribute ran");
}
