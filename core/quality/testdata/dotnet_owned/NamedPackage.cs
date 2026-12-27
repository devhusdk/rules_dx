using System;

namespace Fixtures.DotnetOwned;

public static class NamedPackage
{
    public static Type? Message() => Type.GetType("Google.Protobuf.IMessage, Google.Protobuf");
}
