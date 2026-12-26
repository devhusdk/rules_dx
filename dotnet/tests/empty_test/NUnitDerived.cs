using System;

namespace EmptyTest;

public sealed class NUnitDerivedTests
{
    [NUnitDerived]
    public void Passes() => GC.KeepAlive(this);
}
