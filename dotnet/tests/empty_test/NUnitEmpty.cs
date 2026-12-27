using System;
using NUnit.Framework;

namespace EmptyTest;

[TestFixture]
public class EmptyFixture
{
    public void NotATest() => GC.KeepAlive(this);
}
