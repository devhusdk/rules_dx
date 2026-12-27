using Clock;
using Shop;

var builder = WebApplication.CreateBuilder(args);
builder.Services.AddRedis();
