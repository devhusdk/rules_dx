namespace Greet.Text;

public sealed record Line(string Name)
{
    public string Value => $"Hello, {Name}!";
}
