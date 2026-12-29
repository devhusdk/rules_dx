using Google.Protobuf;

namespace Dx.Fixture.Wire;

/// <summary>Wraps a payload for the wire.</summary>
public static class Envelope
{
    /// <summary>Encodes the text.</summary>
    public static ByteString Encode(string text) => ByteString.CopyFromUtf8(text);
}
