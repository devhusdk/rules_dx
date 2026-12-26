package app;

import com.acme.greeter.Greeter;
import com.acme.shared.Reader;
import com.acme.shared.Writer;

public class App {
    public Greeter greeter(Reader reader, Writer writer) {
        return new Greeter();
    }
}
