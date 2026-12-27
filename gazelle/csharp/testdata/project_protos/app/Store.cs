using Grpc.Health.V1;
using Shop;

namespace App;

public static class Store
{
    public static Cart Make() => new Cart();
}
