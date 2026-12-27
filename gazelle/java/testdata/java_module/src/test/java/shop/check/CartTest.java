package shop.check;

import static org.junit.Assert.assertEquals;

import org.junit.Test;
import shop.Cart;
import shop.item.Item;

public class CartTest {
    @Test
    public void keepsTheItem() {
        assertEquals("tea", new Cart(new Item("tea")).item().name());
    }
}
