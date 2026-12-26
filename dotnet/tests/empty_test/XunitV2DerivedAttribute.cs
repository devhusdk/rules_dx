using System;
using Xunit;

namespace EmptyTest;

[AttributeUsage(AttributeTargets.Method)]
public sealed class XunitV2DerivedAttribute : FactAttribute { }
