using ProtoFixture;
using Xunit;

namespace ProtoConsumer;

public class ExportTests
{
    [Fact]
    public void GeneratedMessagesCarryTheirRuntime()
    {
        var order = new Order { Item = new Item { Name = "pen" } };

        Assert.Equal(order, order.Clone());
    }
}
