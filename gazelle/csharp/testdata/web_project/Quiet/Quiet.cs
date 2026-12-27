using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;

namespace Quiet;

public static class Startup
{
    public static IServiceCollection AddQuiet(this IServiceCollection services, ILogger logger)
    {
        logger.LogInformation("quiet");
        return services;
    }
}
