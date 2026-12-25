using System;

namespace EmptyTest;

public sealed class XunitV2DerivedTests
{
    [XunitV2Derived]
    public void Passes() => GC.KeepAlive(this);
}
