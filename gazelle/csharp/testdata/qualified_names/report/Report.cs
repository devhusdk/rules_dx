namespace Demo.Report;

public static class Report
{
    // Serilog.Log was used here.
    public const string Name = "Polly.Policy";

    public static object Settings() => new Newtonsoft.Json.JsonSerializerSettings();

    public static object Empty() => Google.Protobuf.ByteString.Empty;

    public static object Pipeline() => new Yaml.Parser();
}
