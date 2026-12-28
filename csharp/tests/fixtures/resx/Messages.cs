using System.Globalization;
using System.Resources;

namespace ResxFixture;

public static class Messages
{
    private static readonly ResourceManager Texts = new(
        "messages.Texts",
        typeof(Messages).Assembly
    );

    public static string? Hello => Texts.GetString("Hello", CultureInfo.InvariantCulture);
}
