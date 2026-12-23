# Mains that need more than the public library

Verifies that generation stops, and names the code to change, when a main or a
test needs code that lands in another assembly.

| Directory | Case |
| --- | --- |
| `extension` | The main calls an extension method of an internal class. |
| `member` | The main calls an internal method of a public class. |
| `nested` | The main uses an internal type inside a public class. |
| `tested` | A test uses a type of the main's file. |
