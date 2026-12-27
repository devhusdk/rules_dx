using System;

public static class DocsCsharpSetTest
{
    public static int Main()
    {
        if (new Markdig.MarkdownPipelineBuilder() == null)
        {
            return 1;
        }
        Console.WriteLine("PASS");
        return 0;
    }
}
