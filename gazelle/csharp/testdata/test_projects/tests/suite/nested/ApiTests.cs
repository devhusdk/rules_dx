#if MODERN
using Test = Xunit.FactAttribute;
#else
using NUnit.Framework;
#endif

namespace Acme.Suite.Nested;

public class ApiTests : Base
{
    [Test]
    public void One() => Api.One();
}
