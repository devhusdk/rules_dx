using System;
using NUnit.Framework;

namespace EmptyTest;

[AttributeUsage(AttributeTargets.Method)]
public sealed class NUnitDerivedAttribute : TestAttribute { }
