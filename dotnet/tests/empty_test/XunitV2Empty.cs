using System;
using Xunit;

namespace EmptyTest;

public class EmptyFixture
{
    public void NotATest()
    {
        GC.KeepAlive(this);
        Assert.Fail("a method without an attribute ran");
    }
}
