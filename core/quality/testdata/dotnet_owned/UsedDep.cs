namespace Fixtures.DotnetOwned;

public static class UsedDep
{
    public static int Two() => Dep.One() + 1;
}
