package facade;

import com.acme.shared.ReaderKt;

public class Facade {
    public Object open() {
        return ReaderKt.open();
    }
}
