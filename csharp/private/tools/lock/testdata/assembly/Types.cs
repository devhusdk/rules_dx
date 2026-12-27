namespace Host.Extensions
{
    public static class HostExtensions
    {
        public static int Doubled(this int value) => value * 2;
    }
}

namespace Package.Model
{
    public class Item
    {
        public string Name { get; } = "item";
    }
}

namespace Package.Hidden
{
    internal static class Secret
    {
        public static class Nested { }
    }
}
