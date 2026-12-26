namespace Dx.Fixture.Ledger
{
    /// <summary>Looks up account aliases.</summary>
    public static class Aliases
    {
        /// <summary>Finds an alias.</summary>
        /// <param name="key">The lookup key.</param>
        /// <returns>The alias, or null.</returns>
        public static string? Find(string key)
        {
            return key.Length == 0 ? null : key;
        }

#nullable disable
        /// <summary>Returns its input.</summary>
        /// <param name="key">The text to return.</param>
        /// <returns>The input.</returns>
        public static string Echo(string key)
        {
            return key;
        }

#nullable restore

        /// <summary>Finds the last alias.</summary>
        /// <param name="key">The lookup key.</param>
        /// <returns>The alias, or null.</returns>
        public static string? Last(string? key)
        {
            return key;
        }
    }
}
