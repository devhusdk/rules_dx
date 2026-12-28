package platform

import androidx.test.platform.app.InstrumentationRegistry

class DeviceTest {
    fun context() = InstrumentationRegistry.getInstrumentation().targetContext
}
