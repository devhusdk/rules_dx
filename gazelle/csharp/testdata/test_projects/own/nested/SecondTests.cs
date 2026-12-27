using Xunit;

namespace Acme.Own;

public class SecondTests
{
    [Acme.SlowFactAttribute]
    public void Runs()
    {
    }
}
