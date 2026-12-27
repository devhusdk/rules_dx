package app

import plain.Drawing
import plain.Shape
import platform.greeting

class Demo(val drawing: Drawing, val shape: Shape) {
    val text = greeting()
}
